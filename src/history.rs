//! What was dictated, so that nothing is lost when no text box was focused. Kept in %APPDATA%\Echo\history.json for as
//! long as the user chose, then deleted.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config;
use crate::events::{Event, emit};

/// How long dictations are kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// Not saved at all.
    Off,
    Hour,
    Day,
    #[default]
    Week,
    Month,
    Forever,
}

impl Keep {
    pub const ALL: [Keep; 6] = [Keep::Hour, Keep::Day, Keep::Week, Keep::Month, Keep::Forever, Keep::Off];

    /// In seconds. None: without end.
    pub fn limit(self) -> Option<u64> {
        const HOUR: u64 = 60 * 60;
        match self {
            Keep::Off => Some(0),
            Keep::Hour => Some(HOUR),
            Keep::Day => Some(24 * HOUR),
            Keep::Week => Some(7 * 24 * HOUR),
            Keep::Month => Some(30 * 24 * HOUR),
            Keep::Forever => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    /// Seconds since 1970.
    pub at: u64,
    pub text: String,
}

/// Oldest first. None: not read yet.
static ENTRIES: Mutex<Option<Vec<Entry>>> = Mutex::new(None);

/// Deletes what is due, now and from then on.
pub fn start() {
    thread::spawn(|| {
        loop {
            if let Err(e) = delete_expired() {
                eprintln!("{e}"); // tried again next time
            }
            thread::sleep(Duration::from_secs(20));
        }
    });
}

pub fn list() -> Result<Vec<Entry>, String> {
    let mut list = vec![];
    change(|all| {
        list = all.clone();
        false
    })?;
    Ok(list)
}

pub fn add(text: &str) -> Result<(), String> {
    if config::get().keep == Keep::Off {
        return Ok(());
    }
    change(|all| {
        let id = all.last().map_or(1, |e| e.id + 1);
        all.push(Entry { id, at: now(), text: text.into() });
        true
    })
}

pub fn delete(id: u64) -> Result<(), String> {
    change(|all| {
        let before = all.len();
        all.retain(|e| e.id != id);
        all.len() != before
    })
}

pub fn clear() -> Result<(), String> {
    change(|all| !std::mem::take(all).is_empty())
}

pub fn delete_expired() -> Result<(), String> {
    let limit = config::get().keep.limit();
    change(|all| expire(all, limit, now()))
}

/// True if any were due.
fn expire(all: &mut Vec<Entry>, limit: Option<u64>, now: u64) -> bool {
    let before = all.len();
    if let Some(limit) = limit {
        all.retain(|e| now.saturating_sub(e.at) < limit);
    }
    all.len() != before
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Applies `f`, which tells whether it changed anything, and saves.
fn change(f: impl FnOnce(&mut Vec<Entry>) -> bool) -> Result<(), String> {
    let mut lock = ENTRIES.lock().unwrap();
    let mut all = match lock.take() {
        Some(all) => all,
        None => load()?,
    };
    if f(&mut all) {
        // on failure, the next call reads what is really there
        config::write(&path(), &all).map_err(|e| format!("Cannot save the history: {e}"))?;
        emit(Event::History);
    }
    *lock = Some(all);
    Ok(())
}

fn path() -> PathBuf {
    config::folder().join("history.json")
}

fn load() -> Result<Vec<Entry>, String> {
    match std::fs::read(path()) {
        Ok(b) => Ok(serde_json::from_slice(&b).unwrap_or_default()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        // not taken for an empty history, which would then replace it
        Err(e) => Err(format!("Cannot read the history: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expires_on_time() {
        let all: Vec<Entry> = [1000, 5000].map(|at| Entry { id: at, at, text: "hi".into() }).into();
        let left = |keep: Keep, now| {
            let mut left = all.clone();
            let changed = expire(&mut left, keep.limit(), now);
            assert_eq!(changed, left.len() != all.len());
            left.len()
        };
        assert_eq!(left(Keep::Hour, 1000 + 3599), 2);
        assert_eq!(left(Keep::Hour, 1000 + 3600), 1);
        assert_eq!(left(Keep::Hour, 5000 + 3600), 0);
        assert_eq!(left(Keep::Week, 5000 + 3600), 2);
        assert_eq!(left(Keep::Forever, u64::MAX), 2);
        assert_eq!(left(Keep::Off, 5000), 0);
        assert_eq!(left(Keep::Hour, 0), 2); // the clock was set back
    }

    #[test]
    fn settings_from_before_history_still_load() {
        let c: config::Config = serde_json::from_str(r#"{"hotkey":[120],"mic":null,"lang":"ur","onboarded":true}"#).unwrap();
        assert_eq!((c.keep, c.onboarded, c.lang.as_str()), (Keep::Week, true, "ur"));
    }

    #[test]
    fn saves_and_deletes_on_disk() {
        let folder = std::env::temp_dir().join(format!("echo-test-{}", std::process::id()));
        unsafe { std::env::set_var("APPDATA", &folder) }; // not the user's own history
        let on_disk = || {
            *ENTRIES.lock().unwrap() = None; // as after a restart
            list().unwrap().into_iter().map(|e| e.text).collect::<Vec<_>>()
        };
        assert!(on_disk().is_empty());
        add("one").unwrap();
        add("آج موسم اچھا ہے").unwrap();
        add("three").unwrap();
        assert_eq!(on_disk(), ["one", "آج موسم اچھا ہے", "three"]);
        delete(list().unwrap()[0].id).unwrap();
        delete_expired().unwrap(); // none is due
        assert_eq!(on_disk(), ["آج موسم اچھا ہے", "three"]);
        config::update(|c| c.keep = Keep::Off).unwrap();
        delete_expired().unwrap();
        add("not saved").unwrap();
        assert!(on_disk().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
