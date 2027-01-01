//! The setup and settings window: a web page (in `ui/`, built into the exe) in Windows' own WebView2.

use std::path::PathBuf;

use tao::dpi::{LogicalSize, PhysicalSize};
use tao::event_loop::EventLoopWindowTarget;
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, Theme, WindowBuilder};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute};
use wry::http::{Request, Response, header::CONTENT_TYPE};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

use crate::events::{Event, emit};
use crate::paint;

pub struct Window {
    // in this order, so the view is gone before what it needs
    view: WebView,
    _context: WebContext,
    window: tao::window::Window,
}

impl Window {
    pub fn open(target: &EventLoopWindowTarget<Event>) -> Result<Window, String> {
        let [r, g, b] = paint::CREAM;
        let cream = (r, g, b, 255);
        // the exe's own icon (build.rs)
        let icon = |size| Icon::from_resource(1, Some(PhysicalSize::new(size, size))).ok();
        let window = WindowBuilder::new()
            .with_title("Echo")
            .with_inner_size(LogicalSize::new(1040.0, 720.0))
            .with_min_inner_size(LogicalSize::new(820.0, 600.0))
            .with_theme(Some(Theme::Light))
            .with_background_color(cream)
            .with_window_icon(icon(32))
            .with_taskbar_icon(icon(64))
            .build(target)
            .map_err(|e| format!("Cannot open the window: {e}"))?;
        // the title bar in the page's colours (Windows 11; older versions ignore it)
        for (attribute, [r, g, b]) in [(DWMWA_CAPTION_COLOR, paint::CREAM), (DWMWA_TEXT_COLOR, paint::INK)] {
            let color = u32::from_le_bytes([r, g, b, 0]);
            unsafe { DwmSetWindowAttribute(window.hwnd() as _, attribute as u32, (&raw const color).cast(), 4) };
        }

        let data = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Echo");
        let mut context = WebContext::new(Some(data));
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_custom_protocol("echo".into(), |_, request| serve(request))
            .with_url("echo://localhost/")
            .with_navigation_handler(|url| url.starts_with("echo://localhost") || url.starts_with("http://echo.localhost"))
            .with_ipc_handler(|request| emit(Event::Page(request.into_body())))
            .with_background_color(cream)
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .with_devtools(cfg!(debug_assertions))
            .build(&window)
            .map_err(|e| format!("Cannot open the window. It needs Microsoft Edge WebView2, which is part of Windows 11.\n\n{e}"))?;
        window.set_focus();
        let _ = view.focus();
        Ok(Window { view, _context: context, window })
    }

    pub fn to_front(&self) {
        self.window.set_minimized(false);
        self.window.set_focus();
        let _ = self.view.focus();
    }

    pub fn send(&self, message: &serde_json::Value) {
        let _ = self.view.evaluate_script(&format!("window.receive?.({message})"));
    }
}

fn serve(request: Request<Vec<u8>>) -> Response<std::borrow::Cow<'static, [u8]>> {
    let (kind, body): (&str, &'static [u8]) = match request.uri().path() {
        "/" => ("text/html; charset=utf-8", include_bytes!("../ui/index.html")),
        "/style.css" => ("text/css", include_bytes!("../ui/style.css")),
        "/app.js" => ("text/javascript", include_bytes!("../ui/app.js")),
        "/eb-garamond.woff2" => ("font/woff2", include_bytes!("../ui/eb-garamond.woff2")),
        "/figtree.woff2" => ("font/woff2", include_bytes!("../ui/figtree.woff2")),
        _ => return Response::builder().status(404).body((&[] as &[u8]).into()).unwrap(),
    };
    Response::builder().header(CONTENT_TYPE, kind).body(body.into()).unwrap()
}
