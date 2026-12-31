//! Réglages facultatifs : %LOCALAPPDATA%\BrideTemp\config.txt, une ligne "nom=valeur" par réglage.
use crate::regulator::LIMIT;
use std::{fs, path::PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub limit: f64,
    pub game_mode: bool,
    /// Écrit une ligne par seconde dans journal.csv, pour comparer deux parties.
    pub log: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { limit: LIMIT, game_mode: true, log: false }
    }
}

pub fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("BrideTemp"))
}

fn parse(text: &str) -> Config {
    let mut c = Config::default();
    for (name, value) in text.lines().filter_map(|l| l.split_once('=')) {
        let (value, on) = (value.trim(), matches!(value.trim(), "1" | "on" | "true"));
        match name.trim() {
            "limit" => c.limit = value.parse().ok().filter(|l| (65.0..=95.0).contains(l)).unwrap_or(c.limit),
            "game_mode" => c.game_mode = on,
            "log" => c.log = on,
            _ => {}
        }
    }
    c
}

pub fn load() -> Config {
    folder().and_then(|p| fs::read_to_string(p.join("config.txt")).ok()).map_or_else(Config::default, |t| parse(&t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valeurs_absentes_ou_folles_ignorees() {
        assert_eq!(parse(""), Config::default());
        assert_eq!(parse("limit=150\nbruit\nlimit = abc"), Config::default());
        assert_eq!(parse("limit = 78\r\ngame_mode=0\r\nlog=on"), Config { limit: 78.0, game_mode: false, log: true });
    }
}
