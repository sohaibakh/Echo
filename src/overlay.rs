//! The floating pill at the bottom of the screen while recording and transcribing.
//!
//! A plain layered window, so that it can appear at once, without taking the focus or clicks from the app being
//! dictated into.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::paint::{self, Canvas};
use crate::status::{self, Status};
use crate::{audio, wide};

// at 100% scaling
const WIDTH: f32 = 124.0;
const WIDTH_HANDS_FREE: f32 = 148.0;
const HEIGHT: f32 = 44.0;
/// How far it rises when it appears.
const RISE: f32 = 16.0;
const MARGIN: f32 = 20.0;
const BARS: usize = 9;

/// How long a message stays.
const SHOWN_FOR: Duration = Duration::from_millis(1200);

static THREAD: AtomicU32 = AtomicU32::new(0);
static MESSAGE: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// Shows a few words in the pill for a moment.
pub fn announce(text: String) {
    *MESSAGE.lock().unwrap() = Some((text, Instant::now()));
    wake();
}

/// The status changed.
pub fn wake() {
    unsafe { PostThreadMessageW(THREAD.load(Ordering::SeqCst), WM_APP, 0, 0) };
}

/// Starts the pill's thread. Call it after the event loop is made, which sets the process's DPI awareness.
pub fn start() {
    std::thread::spawn(|| unsafe {
        let class = wide("EchoPill");
        let module = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), lpszClassName: class.as_ptr(), hInstance: module, ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("Echo").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return; // dictation works without it
        }
        THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);

        const TIMER: usize = 1;
        let mut pill: Option<Pill> = None;
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            let s = status::current();
            let busy = matches!(s, Status::Recording | Status::HandsFree | Status::Transcribing);
            // dictating comes first
            let message = MESSAGE.lock().unwrap().as_ref().filter(|(_, at)| !busy && at.elapsed() < SHOWN_FOR).map(|(m, _)| m.clone());
            let wanted = busy || message.is_some();
            if wanted && pill.is_none() {
                SetTimer(hwnd, TIMER, 15, None);
                pill = Some(Pill::new());
            }
            if let Some(p) = &mut pill
                && matches!(msg.message, WM_APP | WM_TIMER)
            {
                // while it leaves, it keeps the words it had
                match message {
                    Some(m) => p.say(&m),
                    None if busy => p.words = None,
                    None => {}
                }
                p.draw(hwnd, &s);
                if p.gone() && !wanted {
                    pill = None;
                    KillTimer(hwnd, TIMER);
                    ShowWindow(hwnd, SW_HIDE);
                } else {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
            }
            DispatchMessageW(&msg);
        }
    });
}

/// A critically damped spring: it goes to its target without overshooting, and when the target changes on the way, it
/// turns around smoothly from where it is.
#[derive(Default)]
struct Spring {
    at: f32,
    speed: f32,
}

impl Spring {
    fn step(&mut self, target: f32, dt: f32) -> f32 {
        const RESPONSE: f32 = 0.32; // seconds
        let w = std::f32::consts::TAU / RESPONSE;
        // the exact solution, so it is stable for any dt
        let (x, decay) = (self.at - target, (-w * dt).exp());
        let c = self.speed + w * x;
        self.at = target + (x + c * dt) * decay;
        self.speed = (self.speed - w * c * dt) * decay;
        self.at
    }
}

struct Pill {
    /// Bottom centre of the pill at rest.
    at: POINT,
    scale: f32,
    since: Instant,
    last: f32,
    level: f32,
    shown: Spring,
    hands_free: Spring,
    writing: Spring,
    /// Windows' "Animation effects" setting: when off, it only fades.
    moves: bool,
    /// A message shown instead of the meter.
    words: Option<(String, Words)>,
}

impl Pill {
    /// On the screen of the app being dictated into.
    fn new() -> Pill {
        unsafe {
            let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut dpi_y) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            let scale = dpi as f32 / 96.0;
            let r = info.rcWork;
            let mut moves = 1i32;
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut moves).cast(), 0);
            Pill {
                at: POINT { x: (r.left + r.right) / 2, y: r.bottom - (MARGIN * scale) as i32 },
                scale,
                since: Instant::now(),
                last: 0.0,
                level: 0.0,
                shown: Spring::default(),
                hands_free: Spring::default(),
                writing: Spring::default(),
                moves: moves != 0,
                words: None,
            }
        }
    }

    fn gone(&self) -> bool {
        self.shown.at < 0.01
    }

    fn message_due(&self) -> bool {
        self.words.is_some() && MESSAGE.lock().unwrap().as_ref().is_some_and(|(_, at)| at.elapsed() < SHOWN_FOR)
    }

    fn say(&mut self, text: &str) {
        if self.words.as_ref().is_none_or(|(t, _)| t != text) {
            self.words = Some((text.into(), unsafe { Words::new(text, self.scale) }));
        }
    }

    fn draw(&mut self, hwnd: HWND, status: &Status) {
        let t = self.since.elapsed().as_secs_f32();
        let dt = (t - self.last).min(0.05);
        self.last = t;
        let on = |yes: bool| yes as u8 as f32;
        let recording = matches!(status, Status::Recording | Status::HandsFree);
        let writing_now = *status == Status::Transcribing;
        let shown = self.shown.step(on(recording || writing_now || self.message_due()), dt).clamp(0.0, 1.0);
        let free = self.hands_free.step(on(*status == Status::HandsFree), dt).clamp(0.0, 1.0);
        // while it leaves, it keeps the look it had
        let writing = if recording || writing_now { self.writing.step(on(writing_now), dt) } else { self.writing.at }.clamp(0.0, 1.0);
        // up at once, down slowly, as the eye expects of a meter
        let heard = if recording { audio::level() } else { 0.0 };
        self.level = heard.max(self.level * (-dt * 6.0).exp());

        // Everything grows from the bottom centre, where it also goes back to.
        let grow = if self.moves { 0.8 + 0.2 * shown } else { 1.0 };
        let rise = if self.moves { RISE * (1.0 - shown) } else { 0.0 };
        let s = self.scale * grow;
        if let Some((_, words)) = &self.words {
            let width = words.width as f32 + 40.0 * self.scale;
            let (w, h) = (width.ceil() as usize + 2, (HEIGHT * self.scale).ceil() as usize + 2);
            let mut c = Canvas::new(w, h);
            let (cx, cy) = (w as f32 / 2.0, h as f32 - 1.0 - HEIGHT * self.scale / 2.0);
            c.pill(cx, cy, width, HEIGHT * self.scale, paint::INK);
            c.pill(cx, cy, width - 4.0 * self.scale, (HEIGHT - 4.0) * self.scale, paint::CREAM);
            words.draw(&mut c, cx, cy, paint::INK);
            let at = POINT { x: self.at.x - w as i32 / 2, y: self.at.y - h as i32 + (rise * self.scale) as i32 };
            unsafe { show(hwnd, &c, at, (shown * 255.0) as u8) };
            return;
        }
        let (w, h) = ((WIDTH_HANDS_FREE * self.scale).ceil() as usize + 2, (HEIGHT * self.scale).ceil() as usize + 2);
        let mut c = Canvas::new(w, h);
        let (cx, cy) = (w as f32 / 2.0, h as f32 - 1.0 - HEIGHT * s / 2.0);
        let width = WIDTH + (WIDTH_HANDS_FREE - WIDTH) * free;
        // Hands-free is the dark one, so you can tell it goes on without the keys.
        c.pill(cx, cy, width * s, HEIGHT * s, paint::mix(paint::INK, paint::CREAM, free));
        c.pill(cx, cy, (width - 4.0) * s, (HEIGHT - 4.0) * s, paint::mix(paint::CREAM, paint::INK, free));

        // a dot, which becomes the "stop" square
        let light = cx + (26.0 - width / 2.0) * s;
        let breath = if self.moves && recording { 1.0 + 0.1 * (t * 3.5).sin() } else { 1.0 };
        let size = (11.0 + 2.0 * free) * breath * s;
        c.rounded(light, cy, size, size, size * (0.5 - 0.25 * free), paint::mix(paint::EMBER, paint::FOREST, writing));

        let bars = paint::mix(paint::INK, paint::LAVENDER, free);
        let gap = 7.5 + 2.0 * free;
        let first = light + 20.0 * s;
        for i in 0..BARS {
            let x = i as f32;
            let bell = 1.0 - ((x - 4.0) / 6.0).powi(2); // tallest in the middle
            let wobble = 0.65 + 0.35 * (t * (9.0 + 1.7 * x) + 2.4 * x).sin();
            let voice = 5.0 + 20.0 * self.level * bell * wobble;
            let wave = 5.0 + 7.0 * (t * 7.0 - x * 0.7).sin().max(0.0); // passing through while writing
            c.pill(first + gap * x * s, cy, 3.0 * s, (voice + (wave - voice) * writing) * s, bars);
        }
        let at = POINT { x: self.at.x - w as i32 / 2, y: self.at.y - h as i32 + (rise * self.scale) as i32 };
        unsafe { show(hwnd, &c, at, (shown * 255.0) as u8) };
    }
}

/// A line of text as coverage, 0 to 255 per pixel.
struct Words {
    width: usize,
    height: usize,
    cover: Vec<u8>,
}

impl Words {
    /// Windows draws it, white on black.
    unsafe fn new(text: &str, scale: f32) -> Words {
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let font = CreateFontW(
                -(17.0 * scale).round() as i32,
                0,
                0,
                0,
                FW_SEMIBOLD as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32, // no coloured edges
                0,
                wide("Segoe UI").as_ptr(),
            );
            let old_font = SelectObject(dc, font);
            let text: Vec<u16> = text.encode_utf16().collect();
            let mut size: SIZE = std::mem::zeroed();
            GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
            let (width, height) = (size.cx.max(1) as usize, size.cy.max(1) as usize);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            let mut cover = vec![0; width * height];
            if !bitmap.is_null() {
                let old = SelectObject(dc, bitmap);
                SetTextColor(dc, 0x00FF_FFFF);
                SetBkMode(dc, TRANSPARENT as i32);
                TextOutW(dc, 0, 0, text.as_ptr(), text.len() as i32);
                GdiFlush();
                let pixels = std::slice::from_raw_parts(bits as *const [u8; 4], cover.len());
                cover.iter_mut().zip(pixels).for_each(|(c, p)| *c = p[1]);
                SelectObject(dc, old);
                DeleteObject(bitmap);
            }
            SelectObject(dc, old_font);
            DeleteObject(font);
            DeleteDC(dc);
            Words { width, height, cover }
        }
    }

    /// Centred on (cx, cy).
    fn draw(&self, c: &mut Canvas, cx: f32, cy: f32, color: paint::Rgb) {
        let (x0, y0) = ((cx - self.width as f32 / 2.0).max(0.0) as usize, (cy - self.height as f32 / 2.0).max(0.0) as usize);
        for y in 0..self.height.min(c.height.saturating_sub(y0)) {
            for x in 0..self.width.min(c.width.saturating_sub(x0)) {
                let a = self.cover[y * self.width + x] as f32 / 255.0;
                let p = &mut c.px[(y0 + y) * c.width + x0 + x];
                for (v, new) in p.iter_mut().zip([color[0], color[1], color[2], 255]) {
                    *v = new as f32 / 255.0 * a + *v * (1.0 - a);
                }
            }
        }
    }
}

unsafe fn show(hwnd: HWND, c: &Canvas, at: POINT, opacity: u8) {
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: c.width as i32,
            biHeight: -(c.height as i32), // top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !bitmap.is_null() {
            let out = std::slice::from_raw_parts_mut(bits as *mut [u8; 4], c.px.len());
            for (o, &[r, g, b, a]) in out.iter_mut().zip(&c.px) {
                *o = [b, g, r, a].map(|v| (v * 255.0).round() as u8);
            }
            let old = SelectObject(dc, bitmap);
            let size = SIZE { cx: c.width as i32, cy: c.height as i32 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: opacity, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(hwnd, screen, &at, &size, dc, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA);
            SelectObject(dc, old);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
}

#[cfg(test)]
mod tests {
    use super::{Spring, Words};

    #[test]
    fn words_are_drawn() {
        let w = unsafe { Words::new("Roman Urdu", 1.0) };
        assert!(w.width > 50 && w.height > 10);
        assert!(w.cover.contains(&255));
    }

    #[test]
    fn spring_settles_without_overshoot() {
        let mut s = Spring::default();
        let mut before = 0.0;
        for _ in 0..60 {
            let at = s.step(1.0, 0.016);
            assert!(at >= before && at <= 1.0);
            before = at;
        }
        assert!(before > 0.999);
        // turned around midway, it doesn't jump
        let mut s = Spring::default();
        let up = (0..8).map(|_| s.step(1.0, 0.016)).last().unwrap();
        assert!((s.step(0.0, 0.016) - up).abs() < 0.15);
    }
}
