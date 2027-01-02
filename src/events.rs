//! What the other threads tell the main thread.

use std::sync::{Mutex, OnceLock};

use tao::event_loop::EventLoopProxy;

use crate::audio::MicInfo;
use crate::hotkey::Capture;

#[derive(Debug)]
pub enum Event {
    /// [`crate::status::current`] changed.
    Status,
    /// Bring up the window: a tray click, or the app was started again.
    Show,
    Quit,
    /// The second hotkey was pressed.
    SwitchLanguage,
    /// A message from the page, as JSON.
    Page(String),
    /// Progress of choosing a new hotkey.
    Capture(Capture),
    Mics(Vec<MicInfo>),
    /// The saved dictations changed.
    History,
    /// The live microphone check.
    Monitor(Monitor),
    /// The app can't work.
    Fatal(String),
}

#[derive(Debug)]
pub enum Monitor {
    Opening,
    Level(f32),
    Failed(String),
}

static PROXY: OnceLock<Mutex<EventLoopProxy<Event>>> = OnceLock::new();

pub fn init(proxy: EventLoopProxy<Event>) {
    let _ = PROXY.set(Mutex::new(proxy));
}

pub fn emit(e: Event) {
    if let Some(p) = PROXY.get() {
        let _ = p.lock().unwrap().send_event(e); // fails only while quitting
    }
}
