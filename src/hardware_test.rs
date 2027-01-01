//! Vérifications sur le vrai matériel : "--test fichier" et "--essai fichier limite secondes".
use crate::{config::Config, core_temp, cpu, engine::Engine, extras, gpu};
use std::{fs::File, io::Write, thread, time::{Duration, Instant}};

/// Débit de calcul sur 8 threads : prouve l'effet réel du bridage.
fn bench() -> f64 {
    let work = || {
        let (start, mut n, mut x) = (Instant::now(), 0u32, 1.0f64);
        while start.elapsed() < Duration::from_millis(2500) {
            for i in 0..100_000 {
                x = std::hint::black_box((x + i as f64).sqrt());
            }
            n += 1;
        }
        n
    };
    let threads: Vec<_> = (0..8).map(|_| thread::spawn(work)).collect();
    threads.into_iter().map(|t| t.join().unwrap() as f64).sum()
}

pub fn self_test(path: &str, read_only: bool) -> std::io::Result<i32> {
    let mut f = File::create(path)?;
    let mut fails = 0;
    let mut check = |ok: bool, name: &str, value: String| {
        fails += !ok as i32;
        writeln!(f, "{} {name} : {value}", if ok { "OK   " } else { "FAIL" })
    };
    let (t, c) = (cpu::Sensor::new().read(), core_temp::read());
    check(t.or(c).is_some(), "CPU sensor", format!("Windows {t:.1?}, Core Temp {c:.1?}"))?;
    let base = cpu::base_clock();
    let turbo = cpu::turbo_clock(base);
    check(turbo > base, "CPU clock", format!("base {base} MHz, turbo {turbo} MHz"))?;
    let t = gpu::Sensor::new().read();
    check(t.is_some(), "GPU sensor", format!("{t:.1?}"))?;
    let t = extras::Ssd::new().read();
    check(t.is_some(), "SSD sensor", format!("{t:?}"))?;
    let mut power = extras::CpuPower::new();
    power.read();
    thread::sleep(Duration::from_secs(2));
    let idle = power.read();
    bench();
    let load = power.read();
    check(idle.is_some() && load > idle, "watts CPU, repos puis charge", format!("{idle:.1?} {load:.1?}"))?;
    let m = extras::memory();
    check(m.is_some(), "RAM used and total", format!("{m:.1?}"))?;
    let b = extras::Battery::new();
    let text = b.describe();
    check(text.is_some(), "battery", format!("{b:?} {text:?}"))?;
    if read_only {
        writeln!(f, "read-only, failures : {fails}")?;
        return Ok(fails);
    }

    let state = || cpu::active().and_then(|s| cpu::read(&s));
    let before = state();
    let mut c = cpu::Limiter::load();
    let base = cpu::base_clock();
    let mut speed = |mhz| {
        let r = c.apply(mhz);
        thread::sleep(Duration::from_secs(1));
        (r, bench())
    };
    let ((r1, full), (r2, half), (r3, turbo)) = (speed(base), speed(base / 2), speed(cpu::turbo_clock(base)));
    c.restore();
    check(r1.is_ok() && r2.is_ok() && half < full * 0.7, "CPU throttled to half, measured speed", format!("{:.0} %", 100.0 * half / full))?;
    check(r3.is_ok() && turbo > full * 1.1, "turbo restored, measured speed", format!("{:.0} %", 100.0 * turbo / full))?;
    let after = state();
    check(before.is_ok() && before == after, "CPU restored", format!("{after:?}"))?;

    if let Some(max) = gpu::max_clock() {
        let mut g = gpu::Limiter::new();
        let mut r = Ok(());
        for _ in 0..4 {
            r = g.apply(max * 57 / 100, max);
            thread::sleep(Duration::from_secs(1));
        }
        g.restore();
        check(r.is_ok(), "GPU command", format!("{r:?}, max clock {max} MHz"))?;
    }
    writeln!(f, "{}", if fails == 0 { "ALL GOOD" } else { "FAILURES" })?;
    Ok(fails)
}

pub fn trial(path: &str, limit: f64, seconds: u32) -> std::io::Result<i32> {
    let mut f = File::create(path)?;
    let mut e = Engine::new(Config { cpu_limit: limit, gpu_limit: limit, ..Config::default() }, false);
    let show = |t: Option<f64>| t.map_or("--".into(), |t| format!("{t:.0}"));
    for i in 0..seconds {
        e.tick();
        let line = writeln!(f, "{i}s CPU {} °C / {} MHz   GPU {} °C / plafond {} MHz {}",
            show(e.cpu_temp), e.cpu.level, show(e.gpu_temp), e.gpu.level, e.error);
        if line.is_err() {
            break; // toujours passer par stop()
        }
        thread::sleep(Duration::from_secs(1));
    }
    e.stop();
    Ok(0)
}
