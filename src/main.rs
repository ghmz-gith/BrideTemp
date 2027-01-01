//! BrideTemp : garde le CPU et le GPU NVIDIA sous une température choisie (82 °C par défaut).
//! Les réglages d'origine sont rendus à la fermeture.
#![windows_subsystem = "windows"]

mod autostart;
mod config;
mod core_temp;
mod cpu;
mod engine;
mod extras;
mod game;
mod gpu;
mod graph;
mod lang;
mod names;
mod hardware_test;
mod perf;
mod regulator;
mod ui;

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    std::process::exit(run(&args));
}

fn run(args: &[&str]) -> i32 {
    match args {
        ["--gpu"] => return gpu::helper(),
        ["--gpu-max"] => return gpu::max_clock_code(),
        ["--test", file, "--lecture"] => return hardware_test::self_test(file, true).unwrap_or(1),
        ["--lecture"] => {
            lang::load();
            return ui::run(false, true);
        } // affiche sans rien modifier
        _ => {}
    }
    lang::load();
    // Une seule instance ; Windows libère le verrou à la fin du programme.
    let name = ui::wide("Local\\BrideTemp");
    let already = unsafe {
        CreateMutexW(null(), 1, name.as_ptr());
        GetLastError() == ERROR_ALREADY_EXISTS
    };
    if already {
        if !ui::show_existing() {
            ui::message(null_mut(), lang::tr("BrideTemp is already running (icon near the clock).", "BrideTemp est déjà lancé (icône près de l'horloge)."));
        }
        return 1;
    }
    match args {
        ["--test", file] => hardware_test::self_test(file, false).unwrap_or(1),
        ["--essai", file, limit, seconds] => match (limit.parse::<f64>(), seconds.parse()) {
            (Ok(l), Ok(s)) => hardware_test::trial(file, l.min(config::load().cpu_limit), s).unwrap_or(1),
            _ => 1,
        },
        _ => ui::run(args.first() == Some(&"--reduit"), false),
    }
}
