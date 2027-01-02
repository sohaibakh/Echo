//! "Start with Windows": the user's own Run entry in the registry, which Task Manager lists under Startup apps.

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::*;

use crate::wide;

/// On the command line when Windows starts the app: stay in the tray.
pub const TRAY: &str = "--tray";

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager notes which entries the user turned off.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "Echo";

pub fn enabled() -> bool {
    is_on(NAME)
}

pub fn set(on: bool) -> Result<(), String> {
    set_entry(NAME, on).map_err(|e| format!("Cannot change the startup setting: {e}"))
}

/// The exe may have been moved since the entry was made.
pub fn refresh() -> Result<(), String> {
    match read(RUN, NAME) {
        Some(_) => write(NAME).map_err(|e| format!("Cannot update the startup setting: {e}")),
        None => Ok(()),
    }
}

fn is_on(name: &str) -> bool {
    // an odd first byte: turned off in Task Manager
    read(RUN, name).is_some() && read(APPROVED, name).and_then(|b| b.first().copied()).is_none_or(|b| b % 2 == 0)
}

fn set_entry(name: &str, on: bool) -> std::io::Result<()> {
    // either way, what Task Manager noted no longer counts
    delete(APPROVED, name)?;
    if on { write(name) } else { delete(RUN, name) }
}

fn write(name: &str) -> std::io::Result<()> {
    let command = wide(&format!("\"{}\" {TRAY}", std::env::current_exe()?.display()));
    let size = size_of_val(command.as_slice()) as u32;
    check(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(name).as_ptr(), REG_SZ, command.as_ptr().cast(), size) })
}

fn delete(key: &str, name: &str) -> std::io::Result<()> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        e => check(e),
    }
}

/// The value's bytes. None: there is no such value.
fn read(key: &str, name: &str) -> Option<Vec<u8>> {
    let (key, name) = (wide(key), wide(name));
    let mut data = vec![0u8; 2048];
    let mut size = data.len() as u32;
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_ANY, std::ptr::null_mut(), data.as_mut_ptr().cast(), &mut size)
    };
    (result == ERROR_SUCCESS).then(|| {
        data.truncate(size as usize);
        data
    })
}

fn check(error: u32) -> std::io::Result<()> {
    if error == ERROR_SUCCESS { Ok(()) } else { Err(std::io::Error::from_raw_os_error(error as i32)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_on_and_off() {
        const TEST: &str = "Echo test"; // not the real entry
        set_entry(TEST, true).unwrap();
        assert!(is_on(TEST));
        let command = read(RUN, TEST).unwrap();
        let text: Vec<u16> = command.as_chunks().0.iter().map(|&b| u16::from_le_bytes(b)).collect();
        assert!(String::from_utf16_lossy(&text).trim_end_matches('\0').ends_with("\" --tray"));
        set_entry(TEST, false).unwrap();
        assert!(!is_on(TEST));
        set_entry(TEST, false).unwrap(); // again is fine
    }
}
