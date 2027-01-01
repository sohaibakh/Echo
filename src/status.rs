//! What the app is doing, shared by the threads; shown in the tray, the window and the floating pill.

use std::sync::Mutex;

use crate::events::{Event, emit};
use crate::overlay;

#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Starting,
    Ready,
    Recording,
    /// Recording without the hotkey held.
    HandsFree,
    Transcribing,
    Error(String),
}

struct State {
    starting: usize, // things not ready yet: the model and the microphone
    recording: bool,
    hands_free: bool,
    queued: usize,
    error: Option<String>, // the last one, until the next recording starts
}

static STATE: Mutex<State> = Mutex::new(State { starting: 2, recording: false, hands_free: false, queued: 0, error: None });

fn change(f: impl FnOnce(&mut State)) {
    f(&mut STATE.lock().unwrap());
    emit(Event::Status);
    overlay::wake();
}

/// Another model is being loaded.
pub fn one_starting() {
    change(|s| s.starting += 1);
}

/// The model or the microphone is ready.
pub fn one_started() {
    change(|s| s.starting -= 1);
}

pub fn set_recording(on: bool) {
    change(|s| {
        s.recording = on;
        s.hands_free = false;
        if on {
            s.error = None;
        }
    });
}

/// The recording goes on without the hotkey held.
pub fn set_hands_free() {
    change(|s| s.hands_free = true);
}

pub fn transcription_queued() {
    change(|s| s.queued += 1);
}

pub fn transcription_done() {
    change(|s| s.queued -= 1);
}

pub fn error(e: String) {
    eprintln!("{e}");
    change(|s| s.error = Some(e));
}

pub fn current() -> Status {
    let s = STATE.lock().unwrap();
    match &s.error {
        _ if s.recording && s.hands_free => Status::HandsFree,
        _ if s.recording => Status::Recording,
        _ if s.queued > 0 => Status::Transcribing,
        _ if s.starting > 0 => Status::Starting,
        Some(e) => Status::Error(e.clone()),
        None => Status::Ready,
    }
}

impl Status {
    /// `hotkey`: as shown to the user, "Ctrl+Alt+Space".
    pub fn label(&self, hotkey: &str) -> String {
        match self {
            Status::Starting => "Getting ready...".into(),
            Status::Ready => format!("Ready. Hold {hotkey} to talk."),
            Status::Recording => "Listening...".into(),
            Status::HandsFree => format!("Hands-free. Press {hotkey} to finish."),
            Status::Transcribing => "Writing...".into(),
            Status::Error(e) => e.clone(),
        }
    }

    pub fn id(&self) -> &'static str {
        match self {
            Status::Starting => "starting",
            Status::Ready => "ready",
            Status::Recording => "recording",
            Status::HandsFree => "hands-free",
            Status::Transcribing => "transcribing",
            Status::Error(_) => "error",
        }
    }
}
