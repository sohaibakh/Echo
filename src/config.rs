//! The user's settings, kept in %APPDATA%\Echo\config.json.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_MENU, VK_SPACE};

use crate::history::Keep;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mic {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Virtual-key codes of the keys to hold.
    pub hotkey: Vec<u16>,
    /// The second hotkey, which goes on to the next language. Empty: none.
    pub switch_key: Vec<u16>,
    /// The languages it goes round.
    pub cycle: Vec<String>,
    /// None: whatever Windows uses by default at the time.
    pub mic: Option<Mic>,
    pub lang: String,
    /// How long dictations are kept.
    pub keep: Keep,
    /// The first-run setup was completed.
    pub onboarded: bool,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            hotkey: vec![VK_CONTROL, VK_MENU, VK_SPACE],
            switch_key: vec![],
            cycle: vec![],
            mic: None,
            lang: "en".into(),
            keep: Keep::default(),
            onboarded: false,
        }
    }
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);

pub fn get() -> Config {
    CONFIG.lock().unwrap().get_or_insert_with(load).clone()
}

/// Changes the settings and saves them.
pub fn update(f: impl FnOnce(&mut Config)) -> Result<(), String> {
    let mut lock = CONFIG.lock().unwrap();
    let c = lock.get_or_insert_with(load);
    f(c);
    write(&path(), c).map_err(|e| format!("Cannot save the settings: {e}"))
}

pub fn folder() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Echo")
}

fn path() -> PathBuf {
    folder().join("config.json")
}

/// Missing or unreadable settings mean a first run.
fn load() -> Config {
    let mut c: Config = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if c.hotkey.is_empty() {
        c.hotkey = Config::default().hotkey;
    }
    c
}

/// Writes `value` as JSON.
pub fn write(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    // replaced in one step, so a crash can't leave half a file
    let new = path.with_extension("json.new");
    std::fs::write(&new, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(new, path)
}
