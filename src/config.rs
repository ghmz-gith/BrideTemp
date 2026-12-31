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
    /// Toujours lire Core Temp, quand la température donnée par Windows est fausse.
    pub core_temp: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { cpu_limit: LIMIT, gpu_limit: LIMIT, game_mode: true, log: false, core_temp: false }
    }
}

pub fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("BrideTemp"))
}

/// Limites acceptées, en °C.
pub const MIN: i32 = 65;
pub const MAX: i32 = 95;

fn parse(text: &str) -> Config {
    let mut c = Config::default();
    let (mut both, mut cpu, mut gpu) = (None, None, None);
    for (name, value) in text.lines().filter_map(|l| l.split_once('=')) {
        let limit = value.trim().parse().ok().filter(|l| (MIN as f64..=MAX as f64).contains(l));
        let on = matches!(value.trim(), "1" | "on" | "true");
        match name.trim() {
            "limit" => both = limit.or(both),
            "cpu_limit" => cpu = limit.or(cpu),
            "gpu_limit" => gpu = limit.or(gpu),
            "game_mode" => c.game_mode = on,
            "log" => c.log = on,
            "core_temp" => c.core_temp = on,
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

/// Remplace les deux limites et garde les autres lignes telles quelles.
fn with_limits(text: &str, cpu: f64, gpu: f64) -> String {
    let kept = text.lines().filter(|l| !matches!(l.split('=').next().unwrap_or("").trim(), "limit" | "cpu_limit" | "gpu_limit"));
    kept.map(|l| format!("{l}\n")).chain([format!("cpu_limit={cpu:.0}\ngpu_limit={gpu:.0}\n")]).collect()
}

pub fn save_limits(cpu: f64, gpu: f64) -> bool {
    let Some(p) = folder() else { return false };
    let file = p.join("config.txt");
    let text = fs::read_to_string(&file).unwrap_or_default();
    fs::create_dir_all(&p).and_then(|_| fs::write(file, with_limits(&text, cpu, gpu))).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valeurs_absentes_ou_folles_ignorees() {
        assert_eq!(parse(""), Config::default());
        assert_eq!(parse("limit=150\nbruit\nlimit = abc"), Config::default());
        assert_eq!(parse("limit = 78\r\ngame_mode=0\r\nlog=on\r\ncore_temp=on"), Config { cpu_limit: 78.0, gpu_limit: 78.0, game_mode: false, log: true, core_temp: true });
    }

    #[test]
    fn enregistrer_les_limites_garde_les_autres_reglages() {
        let text = with_limits("limit=82\r\ngame_mode=off\r\nlog=on\r\ncpu_limit = 70", 85.0, 75.0);
        assert_eq!(text, "game_mode=off\nlog=on\ncpu_limit=85\ngpu_limit=75\n");
        assert_eq!(parse(&text), Config { cpu_limit: 85.0, gpu_limit: 75.0, game_mode: false, log: true, core_temp: false });
        assert_eq!(with_limits(&text, 85.0, 75.0), text);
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
