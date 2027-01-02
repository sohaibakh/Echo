//! The push-to-talk hotkey, and choosing a new one.
//!
//! RegisterHotKey can't do this: it refuses combinations another app has taken, and modifiers, mouse buttons or some
//! single keys on their own. So low-level hooks watch the keys instead. They run before any other app's hotkeys, and
//! the hotkey's main key is kept from everyone else.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Marks the key presses this app simulates, which the hook must not react to.
pub const OWN_INPUT: usize = 0x5748_5350;

/// Progress of choosing a new hotkey.
#[derive(Debug, PartialEq)]
pub enum Capture {
    /// The keys so far.
    Keys(Vec<u16>),
    Done(Vec<u16>),
    Cancelled,
}

#[derive(Debug, PartialEq)]
enum Action {
    Start,
    Stop,
    /// It was the beginning of another shortcut.
    Cancel,
    /// Esc during a hands-free recording.
    Discard,
    /// The second hotkey: on to the next language.
    Switch,
    Capture(Capture),
}

/// Follows the keys. Separate from the hooks, so it can be tested.
struct Engine {
    hotkey: Vec<u16>,
    /// The second hotkey; empty: none.
    switch: Vec<u16>,
    /// A `switch` of modifiers alone is down, and no other key came: it acts when released.
    armed: bool,
    held: Vec<u16>,
    /// Held keys whose press was kept from other apps, so their repeats and release must be too.
    swallowed: Vec<u16>,
    active: bool,
    /// A hands-free recording is going on.
    hands_free: bool,
    capture: Option<Vec<u16>>,
}

impl Engine {
    const fn new() -> Engine {
        Engine { hotkey: vec![], switch: vec![], armed: false, held: vec![], swallowed: vec![], active: false, hands_free: false, capture: None }
    }

    fn in_hotkey(&self, vk: u16) -> bool {
        has(&self.hotkey, vk)
    }

    /// The whole hotkey is down.
    fn complete(&self) -> bool {
        all_held(&self.hotkey, &self.held)
    }

    /// `vk` completed the second hotkey, with nothing else held.
    fn completes_switch(&self, vk: u16) -> bool {
        has(&self.switch, vk) && all_held(&self.switch, &self.held) && self.held.iter().all(|&k| has(&self.switch, k))
    }

    /// Returns whether to keep the key from other apps, and what happened.
    fn key(&mut self, vk: u16, down: bool) -> (bool, Option<Action>) {
        if down { self.down(vk) } else { self.up(vk) }
    }

    fn down(&mut self, vk: u16) -> (bool, Option<Action>) {
        if self.held.contains(&vk) {
            // a repeat
            let main_key = self.active && !is_modifier(vk) && self.in_hotkey(vk);
            return (main_key || self.swallowed.contains(&vk), None);
        }
        self.held.push(vk);
        self.armed = false;

        if let Some(keys) = &mut self.capture {
            self.swallowed.push(vk);
            if vk == VK_ESCAPE && keys.is_empty() {
                self.capture = None;
                return (true, Some(Action::Capture(Capture::Cancelled)));
            }
            keys.push(vk);
            return (true, Some(Action::Capture(Capture::Keys(tidy(keys)))));
        }
        if self.hands_free && vk == VK_ESCAPE && !self.in_hotkey(vk) {
            self.swallowed.push(vk);
            return (true, Some(Action::Discard));
        }
        if self.active {
            // With a hotkey like Ctrl+Win, another key means the user is after Ctrl+Win+Right, not dictation.
            if self.hotkey.iter().all(|&k| is_modifier(k)) && !self.in_hotkey(vk) {
                self.active = false;
                return (false, Some(Action::Cancel));
            }
            return (false, None);
        }
        if self.completes_switch(vk) {
            if self.switch.iter().all(|&k| is_modifier(k)) {
                // it may be the start of another shortcut, like Ctrl+Shift+T
                self.armed = true;
                return (false, None);
            }
            let swallow = !is_modifier(vk);
            if swallow {
                self.swallowed.push(vk);
            }
            return (swallow, Some(Action::Switch));
        }
        // Exactly these keys: F9 must not react to Shift+F9.
        if self.in_hotkey(vk) && self.complete() && self.held.iter().all(|&k| self.in_hotkey(k)) {
            self.active = true;
            let swallow = !is_modifier(vk);
            if swallow {
                self.swallowed.push(vk);
            }
            return (swallow, Some(Action::Start));
        }
        (false, None)
    }

    fn up(&mut self, vk: u16) -> (bool, Option<Action>) {
        self.held.retain(|&k| k != vk);
        let swallow = self.swallowed.contains(&vk);
        self.swallowed.retain(|&k| k != vk);

        if swallow && self.swallowed.is_empty() && self.capture.as_ref().is_some_and(|k| !k.is_empty()) {
            let keys = tidy(&self.capture.take().unwrap());
            return (true, Some(Action::Capture(Capture::Done(keys))));
        }
        if self.armed && has(&self.switch, vk) {
            self.armed = false;
            return (swallow, Some(Action::Switch));
        }
        if self.active && !self.complete() {
            self.active = false;
            return (swallow, Some(Action::Stop));
        }
        (swallow, None)
    }
}

fn has(keys: &[u16], vk: u16) -> bool {
    keys.iter().any(|&h| h == vk || h == either_side(vk))
}

fn all_held(keys: &[u16], held: &[u16]) -> bool {
    !keys.is_empty() && keys.iter().all(|&h| held.iter().any(|&k| h == k || h == either_side(k)))
}

/// One combination is part of the other, so that pressing one would set off both.
pub fn overlap(a: &[u16], b: &[u16]) -> bool {
    let within = |a: &[u16], b: &[u16]| a.iter().all(|&k| b.iter().any(|&o| either_side(o) == either_side(k)));
    !a.is_empty() && !b.is_empty() && (within(a, b) || within(b, a))
}

/// Modifiers first, in the usual order, no key twice. In a combination, left and right count as the same key; on its
/// own, "Right Alt" stays that.
fn tidy(keys: &[u16]) -> Vec<u16> {
    let mut out: Vec<u16> = vec![];
    for &k in keys {
        let k = if keys.len() > 1 { either_side(k) } else { k };
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out.sort_by_key(|&k| [VK_CONTROL, VK_LWIN, VK_MENU, VK_SHIFT].iter().position(|&m| m == either_side(k)).unwrap_or(4));
    out
}

/// Left or right Ctrl: Ctrl, and so on.
fn either_side(vk: u16) -> u16 {
    match vk {
        VK_LCONTROL | VK_RCONTROL => VK_CONTROL,
        VK_LMENU | VK_RMENU => VK_MENU,
        VK_LSHIFT | VK_RSHIFT => VK_SHIFT,
        VK_RWIN => VK_LWIN,
        _ => vk,
    }
}

fn is_modifier(vk: u16) -> bool {
    matches!(either_side(vk), VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN)
}

fn is_mouse(vk: u16) -> bool {
    matches!(vk, VK_MBUTTON | VK_XBUTTON1 | VK_XBUTTON2)
}

static ENGINE: Mutex<Engine> = Mutex::new(Engine::new());
static THREAD: AtomicU32 = AtomicU32::new(0);
/// The press in progress; 0: none. Presses are numbered, so a quick second one isn't taken for the first.
static PRESS: AtomicU64 = AtomicU64::new(0);
/// The last press, held or not.
static LATEST: AtomicU64 = AtomicU64::new(0);
static DISCARDED: AtomicBool = AtomicBool::new(false);
static CANCELLED: AtomicU64 = AtomicU64::new(0);

struct Handlers {
    press: Box<dyn Fn(u64) + Send + Sync>,
    capture: Box<dyn Fn(Capture) + Send + Sync>,
    switch: Box<dyn Fn() + Send + Sync>,
}
static HANDLERS: OnceLock<Handlers> = OnceLock::new();

/// This press of the hotkey is still held.
pub fn held(press: u64) -> bool {
    PRESS.load(Ordering::SeqCst) == press
}

/// The number of the last press. Higher than the one being handled: the hotkey was pressed again.
pub fn latest() -> u64 {
    LATEST.load(Ordering::SeqCst)
}

/// While a hands-free recording goes on, Esc discards it instead of reaching the app in front.
pub fn set_hands_free(on: bool) {
    if on {
        DISCARDED.store(false, Ordering::SeqCst);
    }
    ENGINE.lock().unwrap().hands_free = on;
}

/// Esc was pressed during this hands-free recording.
pub fn discarded() -> bool {
    DISCARDED.load(Ordering::SeqCst)
}

/// This press turned out to be another shortcut.
pub fn cancelled(press: u64) -> bool {
    CANCELLED.load(Ordering::SeqCst) == press
}

pub fn any_held() -> bool {
    PRESS.load(Ordering::SeqCst) != 0
}

/// `switch`: the second hotkey, empty for none.
pub fn set(keys: &[u16], switch: &[u16]) {
    {
        let mut e = ENGINE.lock().unwrap();
        e.hotkey = keys.to_vec();
        e.switch = switch.to_vec();
        e.armed = false;
    }
    hooks_changed();
}

/// The next keys pressed, until all are released, are reported instead of acted on.
pub fn start_capture() {
    ENGINE.lock().unwrap().capture = Some(vec![]);
    hooks_changed();
}

pub fn cancel_capture() {
    if ENGINE.lock().unwrap().capture.take().is_some() {
        hooks_changed();
    }
}

fn hooks_changed() {
    unsafe { PostThreadMessageW(THREAD.load(Ordering::SeqCst), WM_APP, 0, 0) };
}

/// Starts the hook thread. It does nothing else: Windows makes every key press wait for it.
pub fn start(
    press: impl Fn(u64) + Send + Sync + 'static,
    capture: impl Fn(Capture) + Send + Sync + 'static,
    switch: impl Fn() + Send + Sync + 'static,
) {
    let _ = HANDLERS.set(Handlers { press: Box::new(press), capture: Box::new(capture), switch: Box::new(switch) });
    std::thread::spawn(|| unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let mut msg: MSG = std::mem::zeroed();
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE); // creates the message queue
        THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        if SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0).is_null() {
            crate::events::emit(crate::events::Event::Fatal("Windows refused to let Echo watch for the hotkey.".into()));
            return;
        }
        // Only when needed: it is called for every mouse movement.
        let mut mouse: HHOOK = std::ptr::null_mut();
        loop {
            let wanted = {
                let e = ENGINE.lock().unwrap();
                e.capture.is_some() || e.hotkey.iter().chain(&e.switch).any(|&k| is_mouse(k))
            };
            if wanted && mouse.is_null() {
                mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0);
            } else if !wanted && !mouse.is_null() {
                UnhookWindowsHookEx(mouse);
                mouse = std::ptr::null_mut();
            }
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                return;
            }
        }
    });
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    /// The Ctrl that Windows adds to AltGr; nobody pressed it.
    const ALTGR_CTRL: u32 = 0x21D;
    if code == HC_ACTION as i32 {
        let k = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let real = (1..0xFF).contains(&k.vkCode) && k.vkCode != VK_PACKET as u32;
        if k.dwExtraInfo != OWN_INPUT && k.scanCode != ALTGR_CTRL && real {
            let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if on_key(k.vkCode as u16, down) {
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let m = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        let side = if m.mouseData >> 16 == 1 { VK_XBUTTON1 } else { VK_XBUTTON2 };
        let button = match wparam as u32 {
            WM_MBUTTONDOWN => Some((VK_MBUTTON, true)),
            WM_MBUTTONUP => Some((VK_MBUTTON, false)),
            WM_XBUTTONDOWN => Some((side, true)),
            WM_XBUTTONUP => Some((side, false)),
            _ => None,
        };
        if button.is_some_and(|(vk, down)| on_key(vk, down)) {
            return 1;
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

/// Returns whether to keep the key from other apps.
fn on_key(vk: u16, down: bool) -> bool {
    let mut actions = vec![];
    let swallow = {
        let mut e = ENGINE.lock().unwrap();
        // A release goes unseen while a UAC prompt or the lock screen is up. Windows doesn't know about swallowed keys.
        let lost: Vec<u16> =
            e.held.iter().copied().filter(|&k| k != vk && !e.swallowed.contains(&k) && unsafe { GetAsyncKeyState(k as i32) } >= 0).collect();
        for k in lost {
            actions.extend(e.key(k, false).1);
        }
        let (swallow, action) = e.key(vk, down);
        actions.extend(action);
        swallow
    };
    for a in actions {
        act(a);
    }
    swallow
}

fn act(a: Action) {
    let Some(handlers) = HANDLERS.get() else { return };
    match a {
        Action::Start => {
            let press = LATEST.load(Ordering::SeqCst) + 1;
            PRESS.store(press, Ordering::SeqCst);
            LATEST.store(press, Ordering::SeqCst);
            (handlers.press)(press);
        }
        Action::Stop => PRESS.store(0, Ordering::SeqCst),
        Action::Cancel => {
            CANCELLED.store(PRESS.load(Ordering::SeqCst), Ordering::SeqCst);
            PRESS.store(0, Ordering::SeqCst);
        }
        Action::Discard => DISCARDED.store(true, Ordering::SeqCst),
        Action::Switch => (handlers.switch)(),
        Action::Capture(c) => {
            if !matches!(c, Capture::Keys(_)) {
                hooks_changed();
            }
            (handlers.capture)(c);
        }
    }
}

/// Another app has registered this combination. Ours still wins while Echo runs, but the user should know.
pub fn used_elsewhere(keys: &[u16]) -> bool {
    let (mods, main): (Vec<u16>, Vec<u16>) = keys.iter().partition(|&&k| is_modifier(k));
    let &[main] = main.as_slice() else { return false };
    if mods.is_empty() || is_mouse(main) {
        return false;
    }
    let flags = mods.iter().fold(MOD_NOREPEAT, |f, &m| {
        f | match either_side(m) {
            VK_CONTROL => MOD_CONTROL,
            VK_MENU => MOD_ALT,
            VK_SHIFT => MOD_SHIFT,
            _ => MOD_WIN,
        }
    });
    const ID: i32 = 1;
    unsafe {
        let free = RegisterHotKey(std::ptr::null_mut(), ID, flags, main as u32) != 0;
        if free {
            UnregisterHotKey(std::ptr::null_mut(), ID);
        }
        !free
    }
}

/// A single key that types something, which it won't while it is the hotkey.
pub fn types_text(keys: &[u16]) -> bool {
    matches!(keys, &[k] if !is_mouse(k) && !is_modifier(k) && unsafe { MapVirtualKeyW(k as u32, MAPVK_VK_TO_CHAR) } != 0)
}

pub fn names(keys: &[u16]) -> Vec<String> {
    keys.iter().map(|&k| name(k)).collect()
}

fn name(vk: u16) -> String {
    thread_local!(static BUF: RefCell<[u16; 64]> = const { RefCell::new([0; 64]) });
    let fixed = match vk {
        VK_CONTROL => "Ctrl",
        VK_LCONTROL => "Left Ctrl",
        VK_RCONTROL => "Right Ctrl",
        VK_MENU => "Alt",
        VK_LMENU => "Left Alt",
        VK_RMENU => "Right Alt",
        VK_SHIFT => "Shift",
        VK_LSHIFT => "Left Shift",
        VK_RSHIFT => "Right Shift",
        VK_LWIN => "Win",
        VK_RWIN => "Right Win",
        VK_SPACE => "Space",
        VK_RETURN => "Enter",
        VK_TAB => "Tab",
        VK_BACK => "Backspace",
        VK_ESCAPE => "Esc",
        VK_CAPITAL => "Caps Lock",
        VK_APPS => "Menu",
        VK_PAUSE => "Pause",
        VK_SNAPSHOT => "Print Screen",
        VK_INSERT => "Insert",
        VK_DELETE => "Delete",
        VK_HOME => "Home",
        VK_END => "End",
        VK_PRIOR => "Page Up",
        VK_NEXT => "Page Down",
        VK_LEFT => "Left",
        VK_RIGHT => "Right",
        VK_UP => "Up",
        VK_DOWN => "Down",
        VK_NUMLOCK => "Num Lock",
        VK_DIVIDE => "Num /",
        VK_MBUTTON => "Middle mouse",
        VK_XBUTTON1 => "Mouse back",
        VK_XBUTTON2 => "Mouse forward",
        VK_VOLUME_MUTE => "Mute",
        VK_VOLUME_DOWN => "Volume down",
        VK_VOLUME_UP => "Volume up",
        VK_MEDIA_PLAY_PAUSE => "Play/Pause",
        VK_MEDIA_NEXT_TRACK => "Next track",
        VK_MEDIA_PREV_TRACK => "Previous track",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.into();
    }
    if (VK_F1..=VK_F24).contains(&vk) {
        return format!("F{}", vk - VK_F1 + 1);
    }
    // the rest as the keyboard layout names them
    BUF.with_borrow_mut(|buf| unsafe {
        let scan = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC);
        let n = GetKeyNameTextW((scan << 16) as i32, buf.as_mut_ptr(), buf.len() as i32);
        if scan != 0 && n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { format!("Key {vk}") }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(hotkey: &[u16]) -> Engine {
        Engine { hotkey: hotkey.to_vec(), ..Engine::new() }
    }

    const D: u16 = VK_D;

    #[test]
    fn combination() {
        let mut e = engine(&[VK_CONTROL, VK_MENU, VK_SPACE]);
        assert_eq!(e.key(VK_LCONTROL, true), (false, None));
        assert_eq!(e.key(VK_RMENU, true), (false, None));
        assert_eq!(e.key(VK_SPACE, true), (true, Some(Action::Start)));
        assert_eq!(e.key(VK_SPACE, true), (true, None)); // repeat
        assert_eq!(e.key(VK_RMENU, false), (false, Some(Action::Stop)));
        assert_eq!(e.key(VK_SPACE, true), (true, None)); // still held: no spaces typed
        assert_eq!(e.key(VK_SPACE, false), (true, None));
        assert_eq!(e.key(VK_LCONTROL, false), (false, None));
        assert_eq!(e.key(VK_SPACE, true), (false, None)); // an ordinary space
    }

    #[test]
    fn modifiers_only() {
        let mut e = engine(&[VK_CONTROL, VK_LWIN]);
        e.key(VK_LCONTROL, true);
        assert_eq!(e.key(VK_LWIN, true), (false, Some(Action::Start)));
        assert_eq!(e.key(VK_RIGHT, true), (false, Some(Action::Cancel)));
        assert_eq!(e.key(VK_LWIN, false), (false, None));
    }

    #[test]
    fn single_keys_are_exact() {
        let mut e = engine(&[VK_F9]);
        e.key(VK_LSHIFT, true);
        assert_eq!(e.key(VK_F9, true), (false, None));
        e.key(VK_F9, false);
        e.key(VK_LSHIFT, false);
        assert_eq!(e.key(VK_F9, true), (true, Some(Action::Start)));
        assert_eq!(e.key(VK_F9, false), (true, Some(Action::Stop)));

        let mut e = engine(&[VK_RMENU]);
        assert_eq!(e.key(VK_LMENU, true), (false, None));
        e.key(VK_LMENU, false);
        assert_eq!(e.key(VK_RMENU, true), (false, Some(Action::Start)));
    }

    #[test]
    fn escape_discards_only_hands_free() {
        let mut e = engine(&[VK_F9]);
        assert_eq!(e.key(VK_ESCAPE, true), (false, None));
        e.key(VK_ESCAPE, false);
        e.hands_free = true;
        assert_eq!(e.key(VK_ESCAPE, true), (true, Some(Action::Discard)));
        assert_eq!(e.key(VK_ESCAPE, false), (true, None));
        assert_eq!(e.key(VK_F9, true), (true, Some(Action::Start)));
    }

    #[test]
    fn switch_key() {
        let mut e = engine(&[VK_F9]);
        e.switch = vec![VK_CONTROL, D];
        e.key(VK_LCONTROL, true);
        assert_eq!(e.key(D, true), (true, Some(Action::Switch)));
        assert_eq!(e.key(D, true), (true, None)); // a repeat switches once
        assert_eq!(e.key(D, false), (true, None));

        // modifiers alone: on release, and only if they weren't the start of another shortcut
        let mut e = engine(&[VK_F9]);
        e.switch = vec![VK_CONTROL, VK_SHIFT];
        e.key(VK_LCONTROL, true);
        assert_eq!(e.key(VK_LSHIFT, true), (false, None));
        assert_eq!(e.key(VK_LSHIFT, false), (false, Some(Action::Switch)));
        assert_eq!(e.key(VK_LCONTROL, false), (false, None));
        e.key(VK_LCONTROL, true);
        e.key(VK_LSHIFT, true);
        e.key(D, true);
        e.key(D, false);
        assert_eq!(e.key(VK_LSHIFT, false), (false, None));
    }

    #[test]
    fn overlapping() {
        assert!(overlap(&[VK_CONTROL, VK_MENU], &[VK_CONTROL, VK_MENU, D]));
        assert!(overlap(&[VK_RCONTROL], &[VK_CONTROL, D]));
        assert!(!overlap(&[VK_CONTROL, VK_LWIN], &[VK_CONTROL, VK_MENU]));
        assert!(!overlap(&[VK_F9], &[]));
    }

    #[test]
    fn captures() {
        let mut e = engine(&[VK_F9]);
        e.key(VK_RETURN, true); // the key that pressed the "Change" button
        e.capture = Some(vec![]);
        assert_eq!(e.key(VK_RETURN, false), (false, None));
        e.key(D, true);
        assert_eq!(e.key(VK_LCONTROL, true), (true, Some(Action::Capture(Capture::Keys(vec![VK_CONTROL, D])))));
        assert_eq!(e.key(D, false), (true, None));
        assert_eq!(e.key(VK_LCONTROL, false), (true, Some(Action::Capture(Capture::Done(vec![VK_CONTROL, D])))));

        e.capture = Some(vec![]);
        e.key(VK_RCONTROL, true);
        assert_eq!(e.key(VK_RCONTROL, false).1, Some(Action::Capture(Capture::Done(vec![VK_RCONTROL]))));

        e.capture = Some(vec![]);
        assert_eq!(e.key(VK_ESCAPE, true), (true, Some(Action::Capture(Capture::Cancelled))));
        assert_eq!(e.key(VK_ESCAPE, false), (true, None));
    }

    #[test]
    fn key_names() {
        assert_eq!(names(&[VK_CONTROL, VK_F13, VK_XBUTTON1]), ["Ctrl", "F13", "Mouse back"]);
    }
}
