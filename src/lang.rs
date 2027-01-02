//! The languages to choose from.

use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SENGLISHLANGUAGENAME};

use crate::wide;

/// Urdu in Latin letters. No model writes it: it is recognized as Hindi, which sounds the same, then romanized.
pub const ROMAN_URDU: &str = "ur-Latn";

/// The model's code for the language to recognize in.
pub fn spoken(lang: &str) -> &str {
    if lang == ROMAN_URDU { "hi" } else { lang }
}

/// What can be chosen, given the models' languages.
pub fn choices(models: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = models.into_iter().collect();
    if out.iter().any(|l| l == "hi") {
        let after_urdu = out.iter().position(|l| l == "ur").map_or(out.len(), |i| i + 1);
        out.insert(after_urdu, ROMAN_URDU.into());
    }
    out
}

/// The one after `current` in `all`, going round, among those in `cycle`. None: there is nothing to switch to.
pub fn next<'a>(all: &'a [String], cycle: &[String], current: &str) -> Option<&'a str> {
    let at = all.iter().position(|l| l == current).unwrap_or(0);
    (1..all.len()).map(|i| &all[(at + i) % all.len()]).find(|l| cycle.contains(l)).map(String::as_str)
}

/// In English.
pub fn name(code: &str) -> String {
    if code == ROMAN_URDU {
        return "Roman Urdu".into();
    }
    let mut buf = [0u16; 80];
    let locale = wide(&code.replace('_', "-"));
    let n = unsafe { GetLocaleInfoEx(locale.as_ptr(), LOCALE_SENGLISHLANGUAGENAME, buf.as_mut_ptr(), buf.len() as i32) };
    // the length counts the final 0
    if n > 1 { String::from_utf16_lossy(&buf[..n as usize - 1]) } else { code.to_uppercase() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn goes_round_the_chosen_ones() {
        let all = choices(list(&["en", "ru", "hi", "ur"]));
        assert_eq!(all, list(&["en", "ru", "hi", "ur", ROMAN_URDU]));
        let cycle = list(&[ROMAN_URDU, "en"]); // in the list's order, not this one
        assert_eq!(next(&all, &cycle, "en"), Some(ROMAN_URDU));
        assert_eq!(next(&all, &cycle, ROMAN_URDU), Some("en"));
        assert_eq!(next(&all, &cycle, "ru"), Some(ROMAN_URDU)); // from one not in it
        assert_eq!(next(&all, &list(&["en"]), "en"), None);
        assert_eq!(next(&all, &[], "en"), None);
    }

    #[test]
    fn names() {
        assert_eq!(name("en"), "English");
        assert_eq!(name("ur"), "Urdu");
        assert_eq!(name(ROMAN_URDU), "Roman Urdu");
    }
}
