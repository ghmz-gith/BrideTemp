//! Réglages facultatifs : %LOCALAPPDATA%\BrideTemp\config.txt, une ligne "nom=valeur" par réglage.
use crate::regulator::LIMIT;
use std::{fs, path::PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Limites en °C. "limit" règle les deux, "cpu_limit" et "gpu_limit" passent avant.
    pub cpu_limit: f64,
    pub gpu_limit: f64,
    pub game_mode: bool,
    /// Écrit une ligne par seconde dans journal.csv, pour comparer deux parties.
    pub log: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { cpu_limit: LIMIT, gpu_limit: LIMIT, game_mode: true, log: false }
    }
}

pub fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("BrideTemp"))
}

fn parse(text: &str) -> Config {
    let mut c = Config::default();
    let (mut both, mut cpu, mut gpu) = (None, None, None);
    for (name, value) in text.lines().filter_map(|l| l.split_once('=')) {
        let limit = value.trim().parse().ok().filter(|l| (65.0..=95.0).contains(l));
        let on = matches!(value.trim(), "1" | "on" | "true");
        match name.trim() {
            "limit" => both = limit.or(both),
            "cpu_limit" => cpu = limit.or(cpu),
            "gpu_limit" => gpu = limit.or(gpu),
            "game_mode" => c.game_mode = on,
            "log" => c.log = on,
            _ => {}
        }
    }
    c.cpu_limit = cpu.or(both).unwrap_or(c.cpu_limit);
    c.gpu_limit = gpu.or(both).unwrap_or(c.gpu_limit);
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
        assert_eq!(parse("limit = 78\r\ngame_mode=0\r\nlog=on"), Config { cpu_limit: 78.0, gpu_limit: 78.0, game_mode: false, log: true });
    }

    #[test]
    fn limites_separees() {
        let limits = |t: &str| (parse(t).cpu_limit, parse(t).gpu_limit);
        assert_eq!(limits("cpu_limit=85\ngpu_limit=75"), (85.0, 75.0));
        assert_eq!(limits("gpu_limit=70"), (LIMIT, 70.0));
        // La limite commune ne remplace jamais une limite précise, quel que soit l'ordre.
        assert_eq!(limits("cpu_limit=88\nlimit=76"), (88.0, 76.0));
        assert_eq!(limits("limit=76\ncpu_limit=200"), (76.0, 76.0));
    }
}
