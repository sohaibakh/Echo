//! Simulated key presses.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

use crate::hotkey::{self, OWN_INPUT};

/// The hotkey or any modifier is down.
pub fn any_held() -> bool {
    // the high bit: down right now
    hotkey::any_held() || [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].into_iter().any(|vk| unsafe { GetAsyncKeyState(vk as i32) < 0 })
}

/// The other apps don't see the hotkey's main key, so to them Alt or Win is pressed and released alone, which opens a
/// menu and takes the focus from the text field. An unassigned key in between prevents that.
pub fn suppress_menus() {
    const UNASSIGNED: VIRTUAL_KEY = 0xE8;
    send(&[(UNASSIGNED, false), (UNASSIGNED, true)]);
}

/// Ctrl+V, in one call, so that the user's own keystrokes can't land inside it.
pub fn paste() -> Result<(), String> {
    if send(&[(VK_CONTROL, false), (VK_V, false), (VK_V, true), (VK_CONTROL, true)]) {
        Ok(())
    } else {
        Err("Windows blocked the paste. The text is on the clipboard.".into())
    }
}

/// Sends (key, is it a release) pairs.
fn send(keys: &[(VIRTUAL_KEY, bool)]) -> bool {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&(vk, up)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: OWN_INPUT,
                },
            },
        })
        .collect();
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}
