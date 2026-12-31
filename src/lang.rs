//! Langue de l'interface : anglais ou français. Choix gardé dans %LOCALAPPDATA%\BrideTemp\language.txt.
use crate::config;
use std::{fs, sync::atomic::{AtomicBool, Ordering}};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

static FRENCH: AtomicBool = AtomicBool::new(false);

pub fn french() -> bool {
    FRENCH.load(Ordering::Relaxed)
}

/// Le texte dans la langue choisie.
pub fn tr(en: &'static str, fr: &'static str) -> &'static str {
    if french() { fr } else { en }
}

/// Choix enregistré, sinon la langue de Windows.
fn choose(saved: Option<&str>, windows: u16) -> bool {
    match saved.map(str::trim) {
        Some("fr") => true,
        Some("en") => false,
        _ => windows & 0x3FF == 0x0C, // LANG_FRENCH, quel que soit le pays
    }
}

pub fn load() {
    let saved = config::folder().and_then(|p| fs::read_to_string(p.join("language.txt")).ok());
    FRENCH.store(choose(saved.as_deref(), unsafe { GetUserDefaultUILanguage() }), Ordering::Relaxed);
}

pub fn toggle() {
    let on = !FRENCH.fetch_xor(true, Ordering::Relaxed);
    // Dossier non accessible : la langue change quand même, jusqu'à la fermeture.
    if let Some(p) = config::folder() {
        let _ = fs::create_dir_all(&p).and_then(|_| fs::write(p.join("language.txt"), if on { "fr" } else { "en" }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choix_enregistre_puis_langue_de_windows() {
        assert!(choose(None, 0x040C)); // France
        assert!(choose(None, 0x0C0C)); // Canada
        assert!(!choose(None, 0x0409));
        assert!(!choose(Some("en\r\n"), 0x040C));
        assert!(choose(Some("fr"), 0x0409));
        assert!(choose(Some("bruit"), 0x040C));
    }
}
