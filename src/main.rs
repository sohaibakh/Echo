//! Offline push-to-talk dictation: hold the hotkey, speak, release; the text is pasted at the cursor.
//!
//! Threads:
//! - main: the event loop with the tray icon and the window;
//! - hotkey: watches the keys ([`hotkey`]);
//! - recorder: owns the microphone;
//! - transcriber: owns the model, turns speech into text while it is recorded, and pastes it;
//! - history: deletes saved dictations when they are due ([`history`]);
//! - overlay: draws the floating pill ([`overlay`]).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod autostart;
mod config;
mod events;
mod history;
mod hotkey;
mod keys;
mod lang;
mod overlay;
mod paint;
mod resample;
mod roman;
mod speech;
mod status;
mod tray;
mod window;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::json;
use tao::event::{Event as TaoEvent, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, MB_ICONERROR, MB_OK, MessageBoxW};

use audio::Recording;
use events::{Event, Monitor, emit};
use history::Keep;
use hotkey::Capture;
use resample::Resampler;
use speech::{Pack, Recognizer};
use status::Status;

/// Longest single dictation, so that a stuck key can't record forever.
const MAX_RECORDING: Duration = Duration::from_secs(10 * 60);
/// Keep listening at most this long after release.
const TAIL: Duration = Duration::from_millis(120);
/// [`audio::level`] of silence.
const QUIET: f32 = 0.05;
/// After this much silence, the speaker had finished.
const SILENT: Duration = Duration::from_millis(150);
/// The model's memory is freed after this long without dictation. Loading it again takes a fraction of a second.
const IDLE: Duration = Duration::from_secs(2 * 60);
/// Anything shorter is an accidental tap.
const MIN_LENGTH: Duration = Duration::from_millis(300);
/// A press shorter than this can be the first of a double press.
const TAP: Duration = Duration::from_millis(300);
/// How soon after the first press the second has to come.
const DOUBLE_PRESS: Duration = Duration::from_millis(350);

/// What the recorder thread is asked to do.
enum Job {
    /// The hotkey was pressed: record until it is released.
    Press(u64),
    /// Show how loud the chosen microphone is, or stop that.
    Monitor(bool),
}

/// What the transcriber thread is asked to do.
enum Task {
    /// Get the model for the chosen language ready.
    Load,
    /// A recording starts, in the language chosen now. Its audio follows, then its end.
    Begin,
    /// 16 kHz mono.
    Audio(Vec<f32>),
    /// `keep`: false if it is discarded.
    End { keep: bool },
}

/// A message from the page.
#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Page {
    Ready,
    /// `switch`: of the second hotkey.
    StartCapture { switch: bool },
    CancelCapture,
    ListMics,
    SetMic { mic: Option<config::Mic> },
    Monitor { on: bool },
    SetLang { lang: String },
    SetCycle { cycle: Vec<String> },
    RemoveSwitchKey,
    SetKeep { keep: Keep },
    SetAutostart { on: bool },
    CopyText { id: u64 },
    DeleteText { id: u64 },
    ClearHistory,
    FinishSetup,
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn show_error(e: &str) {
    eprintln!("{e}");
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(e).as_ptr(), wide("Echo").as_ptr(), MB_OK | MB_ICONERROR) };
}

fn main() {
    // started by Windows, not by the user
    let quiet = std::env::args().any(|a| a == autostart::TRAY);
    if !only_instance(quiet) {
        return; // the running one shows its window
    }
    if let Err(e) = run(quiet) {
        show_error(&e);
        std::process::exit(1);
    }
}

/// False if Echo is running already; that one is then asked to show its window, unless this start is `quiet`.
fn only_instance(quiet: bool) -> bool {
    unsafe {
        let event: HANDLE = CreateEventW(std::ptr::null(), 0, 0, wide("Local\\Echo.Show").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !quiet {
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(event);
            }
            return false;
        }
        let event = event as usize;
        thread::spawn(move || {
            while WaitForSingleObject(event as HANDLE, INFINITE) == 0 {
                emit(Event::Show);
            }
        });
        true
    }
}

fn run(quiet: bool) -> Result<(), String> {
    let packs = speech::packs();
    let langs = lang::choices(packs.iter().flat_map(|p| p.langs.clone()));
    if !langs.contains(&config::get().lang) {
        config::update(|c| c.lang = langs[0].clone())?;
    }

    let event_loop = EventLoopBuilder::<Event>::with_user_event().build();
    events::init(event_loop.create_proxy());
    overlay::start();
    history::start();

    let (jobs, job_rx) = mpsc::channel();
    let (tasks, task_rx) = mpsc::channel();
    let on_press = jobs.clone();
    hotkey::start(
        move |press| {
            let _ = on_press.send(Job::Press(press));
        },
        |c| emit(Event::Capture(c)),
        || emit(Event::SwitchLanguage),
    );
    let recordings = tasks.clone();
    thread::spawn(move || recorder(job_rx, recordings));
    thread::spawn(move || transcriber(task_rx, packs));

    let mut app = App { tray: tray::Tray::new()?, window: None, jobs, tasks, langs, hotkey: String::new(), note: "", switch_note: "", capturing_switch: false };
    app.hotkey_changed();
    // the setup can't be done from the tray
    if !quiet || !config::get().onboarded {
        emit(Event::Show);
    }
    report(autostart::refresh());

    event_loop.run(move |event, target, flow| {
        *flow = ControlFlow::Wait;
        match event {
            TaoEvent::UserEvent(Event::Quit) => *flow = ControlFlow::Exit,
            TaoEvent::UserEvent(Event::Fatal(e)) => {
                show_error(&e);
                *flow = ControlFlow::ExitWithCode(1);
            }
            TaoEvent::UserEvent(Event::Show) => match &app.window {
                Some(w) => w.to_front(),
                None => match window::Window::open(target) {
                    Ok(w) => app.window = Some(w),
                    Err(e) => show_error(&e),
                },
            },
            TaoEvent::UserEvent(e) => app.handle(e),
            TaoEvent::WindowEvent { event: WindowEvent::CloseRequested, .. } => app.close_window(),
            _ => {}
        }
    })
}

/// The main thread's state.
struct App {
    tray: tray::Tray,
    /// Exists only while open: the web view takes more memory than everything else together.
    window: Option<window::Window>,
    jobs: Sender<Job>,
    tasks: Sender<Task>,
    langs: Vec<String>,
    /// As shown to the user.
    hotkey: String,
    /// What to know about this hotkey.
    note: &'static str,
    /// The same for the second one.
    switch_note: &'static str,
    /// The keys being chosen are for the second hotkey.
    capturing_switch: bool,
}

impl App {
    fn handle(&mut self, e: Event) {
        match e {
            Event::Status => {
                self.show_status();
                self.send_state();
            }
            Event::Capture(Capture::Keys(k)) => self.send(json!({ "type": "capture", "keys": hotkey::names(&k) })),
            Event::Capture(Capture::Cancelled) => self.send(json!({ "type": "capture", "keys": null })),
            Event::Capture(Capture::Done(k)) => {
                self.choose(k);
                self.send(json!({ "type": "capture", "keys": null }));
            }
            Event::SwitchLanguage => self.switch_language(),
            Event::History => self.send_history(),
            Event::Mics(mics) => self.send(json!({ "type": "mics", "mics": mics })),
            Event::Monitor(m) => self.send(match m {
                Monitor::Opening => json!({ "type": "monitor" }),
                Monitor::Level(level) => json!({ "type": "monitor", "level": level }),
                Monitor::Failed(error) => json!({ "type": "monitor", "error": error }),
            }),
            Event::Page(json) => match serde_json::from_str(&json) {
                Ok(p) => self.page(p),
                Err(e) => eprintln!("page sent {json}: {e}"),
            },
            Event::Show | Event::Quit | Event::Fatal(_) => unreachable!("handled by the event loop"),
        }
    }

    fn page(&mut self, p: Page) {
        match p {
            Page::Ready => {
                self.send_state();
                self.send_history();
            }
            Page::StartCapture { switch } => {
                self.capturing_switch = switch;
                hotkey::start_capture();
            }
            Page::CancelCapture => hotkey::cancel_capture(),
            Page::ListMics => {
                // not here: a slow audio driver would freeze the window
                thread::spawn(|| emit(Event::Mics(audio::list())));
            }
            Page::SetMic { mic } => {
                self.save(|c| c.mic = mic);
                let _ = self.jobs.send(Job::Monitor(true));
                self.send_state();
            }
            Page::Monitor { on } => {
                let _ = self.jobs.send(Job::Monitor(on));
            }
            Page::SetLang { lang } => self.set_lang(lang),
            Page::SetCycle { cycle } => {
                self.save(|c| c.cycle = cycle);
                self.send_state();
            }
            Page::RemoveSwitchKey => {
                self.save(|c| c.switch_key.clear());
                self.hotkey_changed();
            }
            Page::SetKeep { keep } => {
                report(config::update(|c| c.keep = keep).and_then(|()| history::delete_expired()));
                self.send_state();
            }
            Page::CopyText { id } => report(history::list().and_then(|all| match all.into_iter().find(|e| e.id == id) {
                Some(e) => copy(e.text),
                None => Ok(()), // just expired
            })),
            Page::DeleteText { id } => report(history::delete(id)),
            Page::ClearHistory => report(history::clear()),
            Page::SetAutostart { on } => {
                report(autostart::set(on));
                self.send_state();
            }
            Page::FinishSetup => {
                self.save(|c| c.onboarded = true);
                self.send_state();
            }
        }
    }

    fn save(&self, f: impl FnOnce(&mut config::Config)) {
        report(config::update(f));
    }

    fn send_history(&self) {
        if self.window.is_some() {
            match history::list() {
                Ok(all) => self.send(json!({ "type": "history", "entries": all })),
                Err(e) => status::error(e),
            }
        }
    }

    fn set_lang(&mut self, lang: String) {
        self.save(|c| c.lang = lang);
        let _ = self.tasks.send(Task::Load);
        self.show_status();
        self.send_state();
    }

    fn switch_language(&mut self) {
        let c = config::get();
        match lang::next(&self.langs, &c.cycle, &c.lang) {
            Some(next) => {
                let next = next.to_string();
                overlay::announce(lang::name(&next));
                self.set_lang(next);
            }
            None => overlay::announce("Choose 2 languages in Echo".into()),
        }
    }

    /// `keys`: just pressed, for the hotkey being chosen.
    fn choose(&mut self, keys: Vec<u16>) {
        let c = config::get();
        let other = if self.capturing_switch { &c.hotkey } else { &c.switch_key };
        if hotkey::overlap(&keys, other) {
            let note = "Those keys clash with the other hotkey. Try different ones.";
            if self.capturing_switch {
                self.switch_note = note;
            } else {
                self.note = note;
            }
            self.send_state();
            return;
        }
        if self.capturing_switch {
            self.save(|c| c.switch_key = keys);
        } else {
            self.save(|c| c.hotkey = keys);
        }
        self.hotkey_changed();
    }

    fn hotkey_changed(&mut self) {
        let c = config::get();
        hotkey::set(&c.hotkey, &c.switch_key);
        self.hotkey = hotkey::names(&c.hotkey).join("+");
        let note = |keys: &[u16]| {
            if hotkey::used_elsewhere(keys) {
                "Another app uses this too. While Echo is running, Echo gets it."
            } else if hotkey::types_text(keys) {
                "This key won't type anything while Echo is running."
            } else {
                ""
            }
        };
        (self.note, self.switch_note) = (note(&c.hotkey), note(&c.switch_key));
        self.show_status();
        self.send_state();
    }

    fn show_status(&self) {
        self.tray.show(&status::current(), &self.hotkey, &lang::name(&config::get().lang));
    }

    fn send_state(&self) {
        let c = config::get();
        let s = status::current();
        self.send(json!({
            "type": "state",
            "onboarded": c.onboarded,
            "hotkey": hotkey::names(&c.hotkey),
            "note": self.note,
            "switchKey": hotkey::names(&c.switch_key),
            "switchNote": self.switch_note,
            "cycle": c.cycle,
            "mic": c.mic,
            "lang": c.lang,
            "langs": self.langs,
            "keep": c.keep,
            "autostart": autostart::enabled(),
            "keeps": Keep::ALL.map(|k| json!({ "id": k, "seconds": k.limit() })),
            "status": s.id(),
            "statusText": if s == Status::Ready { "Ready".into() } else { s.label(&self.hotkey) },
        }));
    }

    fn send(&self, message: serde_json::Value) {
        if let Some(w) = &self.window {
            w.send(&message);
        }
    }

    /// Dictation goes on; the tray icon brings the window back.
    fn close_window(&mut self) {
        self.window = None;
        hotkey::cancel_capture();
        let _ = self.jobs.send(Job::Monitor(false));
    }
}

fn report(result: Result<(), String>) {
    if let Err(e) = result {
        status::error(e);
    }
}

fn copy(text: String) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).map_err(|e| format!("Clipboard: {e}"))
}

fn recorder(jobs: Receiver<Job>, out: Sender<Task>) {
    // The first time a process opens the microphone can take many seconds (antivirus programs check it then); after
    // that, milliseconds. So get it over with before the first dictation.
    if let Err(e) = Recording::start(config::get().mic.as_ref()) {
        status::error(e);
    }
    status::one_started();

    let mut monitor: Option<Recording> = None;
    // The presses up to this one are dealt with: a hands-free recording takes three.
    let mut done = 0;
    loop {
        let job = match &monitor {
            None => jobs.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(_) => jobs.recv_timeout(Duration::from_millis(40)),
        };
        match job {
            Ok(Job::Monitor(on)) => {
                monitor = None;
                if on {
                    monitor = start_monitor();
                }
            }
            Ok(Job::Press(press)) if press <= done => {}
            Ok(Job::Press(press)) => {
                let monitoring = monitor.take().is_some();
                done = press;
                report(record(press, &mut done, &out));
                status::set_recording(false);
                if monitoring {
                    monitor = start_monitor();
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(m) = &monitor {
                    if m.failed() {
                        monitor = None;
                        emit(Event::Monitor(Monitor::Failed("The microphone was disconnected.".into())));
                    } else {
                        m.take(); // only its loudness matters
                        emit(Event::Monitor(Monitor::Level(audio::level())));
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn start_monitor() -> Option<Recording> {
    emit(Event::Monitor(Monitor::Opening));
    Recording::start(config::get().mic.as_ref()).map_err(|e| emit(Event::Monitor(Monitor::Failed(e)))).ok()
}

/// A recording that is transcribed while it goes on. Ended by [`Feed::finish`]; otherwise, what was said is discarded.
struct Feed<'a> {
    recording: Option<Recording>,
    resampler: Resampler,
    out: &'a Sender<Task>,
    fed: Instant,
    /// When there was last something to hear.
    heard: Instant,
}

impl Feed<'_> {
    fn start(out: &Sender<Task>) -> Result<Feed<'_>, String> {
        let _ = out.send(Task::Begin); // first: the model may have to be loaded
        let recording = Recording::start(config::get().mic.as_ref()).inspect_err(|_| {
            let _ = out.send(Task::End { keep: false });
        })?;
        let resampler = Resampler::new(recording.rate);
        Ok(Feed { recording: Some(recording), resampler, out, fed: Instant::now(), heard: Instant::now() })
    }

    /// Waits a moment, passing on what is heard.
    fn pause(&mut self) {
        thread::sleep(Duration::from_millis(5));
        if audio::level() > QUIET {
            self.heard = Instant::now();
        }
        if self.fed.elapsed() > Duration::from_millis(100)
            && let Some(r) = &self.recording
        {
            self.fed = Instant::now();
            let _ = self.out.send(Task::Audio(self.resampler.push(r.take())));
        }
    }

    fn failed(&self) -> bool {
        self.recording.as_ref().is_some_and(|r| r.failed())
    }

    /// People let go of the keys on their last syllable, so this listens a little longer, unless they were silent already.
    fn finish(mut self) {
        let t = Instant::now();
        while t.elapsed() < TAIL && (self.heard.elapsed() < SILENT || t.elapsed() < Duration::from_millis(30)) {
            self.pause();
        }
        let Some(recording) = self.recording.take() else { return };
        let (rest, error) = recording.stop();
        if let Some(e) = error {
            status::error(format!("Microphone: {e}")); // still transcribe what was heard before it
        }
        let mut pcm = self.resampler.push(rest);
        pcm.extend(std::mem::replace(&mut self.resampler, Resampler::new(resample::RATE)).finish());
        status::transcription_queued();
        let _ = self.out.send(Task::Audio(pcm));
        let _ = self.out.send(Task::End { keep: true });
    }
}

impl Drop for Feed<'_> {
    fn drop(&mut self) {
        if self.recording.is_some() {
            let _ = self.out.send(Task::End { keep: false });
        }
    }
}

/// Records while the hotkey is held or, after a double press, until it is pressed again. Nothing comes of it if it was too
/// short to be speech, discarded, or the keys were another shortcut. `done`: set to the last press this used up.
fn record(press: u64, done: &mut u64, out: &Sender<Task>) -> Result<(), String> {
    if !hotkey::held(press) {
        return Ok(()); // released before we got to it
    }
    keys::suppress_menus();
    let t = Instant::now();
    let mut feed = Feed::start(out)?;
    status::set_recording(true);

    while hotkey::held(press) && t.elapsed() < MAX_RECORDING && !feed.failed() {
        feed.pause();
    }
    let held_for = t.elapsed();
    // A short press may be the first of two. Keep recording meanwhile, so that nothing said is lost.
    if held_for < TAP {
        while hotkey::latest() == press && t.elapsed() < held_for + DOUBLE_PRESS && !hotkey::cancelled(press) {
            feed.pause();
        }
    }
    let second = hotkey::latest();
    let hands_free = held_for < TAP && second != press && !hotkey::cancelled(press);
    if hands_free {
        keys::suppress_menus();
        hotkey::set_hands_free(true);
        status::set_hands_free();
        while hotkey::latest() == second
            && !hotkey::discarded()
            && !hotkey::cancelled(second)
            && t.elapsed() < MAX_RECORDING
            && !feed.failed()
        {
            feed.pause();
        }
        hotkey::set_hands_free(false);
        *done = hotkey::latest();
        keys::suppress_menus(); // for the press that ended it
        if hotkey::discarded() || hotkey::cancelled(second) {
            return Ok(());
        }
    } else if hotkey::cancelled(press) || held_for + TAIL < MIN_LENGTH {
        return Ok(());
    }
    feed.finish();
    Ok(())
}

/// Keeps only the chosen language's model in memory, and that only while it is in use.
fn transcriber(tasks: Receiver<Task>, packs: Vec<Pack>) {
    let mut loaded: Option<(Pack, Recognizer)> = None;
    let mut next = Some(Task::Load);
    let mut first = true;
    loop {
        let task = match next.take() {
            Some(t) => t,
            None if loaded.is_none() => match tasks.recv() {
                Ok(t) => t,
                Err(_) => return,
            },
            None => match tasks.recv_timeout(IDLE) {
                Ok(t) => t,
                Err(RecvTimeoutError::Timeout) => {
                    loaded = None; // loaded again while the user starts to speak
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        let lang = config::get().lang;
        let pack = packs.iter().find(|p| p.langs.iter().any(|l| l == lang::spoken(&lang))).unwrap_or(&packs[0]);
        if loaded.as_ref().is_none_or(|(p, _)| p != pack) {
            loaded = None; // frees its memory first
            let shown = !first && matches!(task, Task::Load);
            if shown {
                status::one_starting();
            }
            match Recognizer::load(pack) {
                Ok(r) => loaded = Some((pack.clone(), r)),
                Err(e) if first => return emit(Event::Fatal(e)),
                Err(e) => status::error(e),
            }
            if shown || first {
                status::one_started();
            }
            first = false;
        }
        if let Task::Begin = task
            && dictate(loaded.as_ref().map(|(_, r)| r), &lang, &tasks)
        {
            next = Some(Task::Load);
        }
    }
}

/// Transcribes one recording as it comes in, then pastes the text. True if another language was chosen meanwhile.
fn dictate(speech: Option<&Recognizer>, lang: &str, tasks: &Receiver<Task>) -> bool {
    let mut dictation = speech.map(|s| s.dictation(lang::spoken(lang)));
    let (mut heard, mut changed) = (0, false);
    for task in tasks {
        match task {
            Task::Audio(pcm) => {
                heard += pcm.len();
                if let Some(Ok(d)) = &mut dictation {
                    d.push(&pcm);
                }
            }
            Task::Load => changed = true,
            Task::Begin => unreachable!("one recording at a time"),
            Task::End { keep } => {
                if keep {
                    let t = Instant::now();
                    match dictation {
                        Some(Ok(d)) => {
                            let mut text = d.finish();
                            if lang == lang::ROMAN_URDU {
                                text = roman::romanize(&text);
                            }
                            eprintln!("the last of {:.1} s transcribed in {:?}", heard as f32 / resample::RATE as f32, t.elapsed());
                            report(paste(text, heard));
                        }
                        Some(Err(e)) => status::error(e),
                        None => {} // loading it failed, which was shown
                    }
                    status::transcription_done();
                }
                break;
            }
        }
    }
    changed
}

/// `heard`: samples the text comes from.
fn paste(text: String, heard: usize) -> Result<(), String> {
    if text.is_empty() {
        if heard < resample::RATE as usize {
            return Ok(()); // a short press by accident
        }
        let mic = config::get().mic.map_or("the Windows default microphone".into(), |m| m.name);
        return Err(format!("No speech heard from {mic}. Try another microphone in Settings."));
    }
    report(history::add(&text)); // first, as nobody can tell whether the paste lands anywhere
    // A held Alt or Shift would turn Ctrl+V into another shortcut. This also holds the text back while the user is
    // already dictating the next phrase.
    while keys::any_held() {
        thread::sleep(Duration::from_millis(5));
    }
    copy(text)?;
    keys::paste()?;
    // Apps read the clipboard some time after the keystroke: don't let the next phrase replace it too early.
    thread::sleep(Duration::from_millis(150));
    Ok(())
}
