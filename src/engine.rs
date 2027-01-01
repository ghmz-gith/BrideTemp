//! Boucle de contrôle : une lecture et un ajustement par seconde.
use crate::{config::{self, Config}, core_temp, cpu, extras::{self, SsdTemp}, game, gpu, lang::tr, names, regulator::{Range, Regulator}};
use std::{collections::VecDeque, fs::File, io::Write};

const SSD_PERIOD: u32 = 10; // secondes : un SSD chauffe lentement

/// Secondes gardées pour le graphique.
pub const HISTORY: usize = 300;

/// Une seconde de mesures ; NaN si la valeur est inconnue.
#[derive(Clone, Copy)]
pub struct Sample {
    pub cpu_temp: f32,
    pub gpu_temp: f32,
    pub cpu_mhz: f32,
    pub gpu_mhz: f32,
}

pub struct Engine {
    pub history: VecDeque<Sample>,
    cpu_sensor: cpu::Sensor,
    gpu_sensor: gpu::Sensor,
    cpu_limiter: cpu::Limiter,
    gpu_limiter: gpu::Limiter,
    ssd_sensor: extras::Ssd,
    power_sensor: extras::CpuPower,
    battery_sensor: extras::Battery,
    ticks: u32,
    read_only: bool,
    pub config: Config,
    detector: game::Detector,
    log: Option<File>,
    base: i32,
    pub gpu_present: bool,
    pub ssd: Option<SsdTemp>,
    pub ssd_peak: f64,
    pub cpu_watts: Option<f64>,
    pub memory: Option<(f64, f64)>,
    pub battery: Option<String>,
    pub cpu: Regulator,
    pub gpu: Regulator,
    pub cpu_temp: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub cpu_peak: f64,
    pub gpu_peak: f64,
    pub error: String,
    cpu_name: String,
    ram: names::Ram,
}

impl Engine {
    pub fn new(config: Config, read_only: bool) -> Self {
        let base = cpu::base_clock();
        let turbo = cpu::turbo_clock(base);
        let gpu_max = gpu::max_clock();
        let max = gpu_max.unwrap_or(2100);
        let (cpu_limit, gpu_limit) = (config.cpu_limit, config.gpu_limit);
        let log = config.log.then(open_log).flatten();
        Self {
            history: VecDeque::with_capacity(HISTORY),
            detector: game::Detector::default(),
            log,
            base,
            gpu_present: gpu_max.is_some(),
            config,
            cpu_sensor: cpu::Sensor::new(),
            gpu_sensor: gpu::Sensor::new(),
            cpu_limiter: cpu::Limiter::load(),
            gpu_limiter: gpu::Limiter::new(),
            ssd_sensor: extras::Ssd::new(),
            power_sensor: extras::CpuPower::new(),
            battery_sensor: extras::Battery::new(),
            ticks: 0,
            read_only,
            ssd: None,
            ssd_peak: 0.0,
            cpu_watts: None,
            memory: None,
            battery: None,
            cpu: Regulator::new(base * 35 / 100, turbo, base * 60 / 100, cpu_limit),
            // En charge, une carte descend rarement sous la moitié de sa fréquence maximale.
            gpu: Regulator::new(max / 2, max, max * 57 / 100, gpu_limit),
            cpu_temp: None,
            gpu_temp: None,
            cpu_peak: 0.0,
            gpu_peak: 0.0,
            error: String::new(),
            cpu_name: names::cpu(),
            ram: names::Ram::read(),
        }
    }

    /// Informations d'affichage, lues seulement quand la fenêtre est ouverte.
    pub fn refresh_details(&mut self) {
        self.cpu_watts = self.power_sensor.read();
        self.memory = extras::memory();
        self.battery = self.battery_sensor.describe();
    }

    pub fn set_limits(&mut self, cpu: f64, gpu: f64) {
        (self.config.cpu_limit, self.config.gpu_limit) = (cpu, gpu);
        self.cpu.set_limit(cpu);
        self.gpu.set_limit(gpu);
    }

    /// Matériel : CPU, GPU, SSD, RAM et batterie. Vide si le nom est inconnu.
    pub fn names(&self) -> [String; 4] {
        let last: Vec<String> = [self.ram.describe(), self.battery_sensor.name.clone()].into_iter().filter(|s| !s.is_empty()).collect();
        [self.cpu_name.clone(), self.gpu_sensor.name.clone(), self.ssd_sensor.name(self.ssd).into(), last.join("  ·  ")]
    }

    pub fn gaming(&self) -> bool {
        self.detector.active
    }

    /// Bureau : pas de turbo, le PC reste frais et silencieux. Jeu : turbo tant que c'est froid,
    /// et des planchers assez hauts pour que l'image ne se fige pas.
    fn ranges(&self) -> (Range, Range) {
        let (base, turbo, gpu) = (self.base, self.cpu.max, self.gpu.max);
        if self.gaming() {
            (Range { floor: base * 80 / 100, ceiling: turbo }, Range { floor: gpu * 62 / 100, ceiling: gpu })
        } else {
            (Range { floor: base * 50 / 100, ceiling: base }, Range { floor: gpu / 2, ceiling: gpu })
        }
    }

    pub fn tick(&mut self) {
        if self.ticks % SSD_PERIOD == 0 {
            self.ssd = self.ssd_sensor.read();
            self.ssd_peak = self.ssd_peak.max(self.ssd.map_or(0.0, |s| s.temp));
        }
        self.ticks = self.ticks.wrapping_add(1);
        // Core Temp ne sert que si Windows ne donne rien, ou si l'utilisateur l'impose.
        let windows = if self.config.core_temp { None } else { self.cpu_sensor.read() };
        self.cpu_temp = windows.or_else(core_temp::read);
        self.gpu_temp = self.gpu_sensor.read();
        self.cpu_peak = self.cpu_peak.max(self.cpu_temp.unwrap_or(0.0));
        self.gpu_peak = self.gpu_peak.max(self.gpu_temp.unwrap_or(0.0));
        if self.config.game_mode {
            self.detector.update(game::full_screen());
        }
        let (cpu_range, gpu_range) = self.ranges();
        let cpu_mhz = self.cpu.update(self.cpu_temp, cpu_range);
        let gpu_mhz = self.gpu.update(self.gpu_temp, gpu_range);
        self.write_log();
        self.remember();

        self.error.clear();
        if self.cpu_temp.is_none() {
            self.error += tr("No CPU temperature: install and open Core Temp. ", "Pas de température CPU : installe et ouvre Core Temp. ");
        }
        if self.gpu_present && self.gpu_temp.is_none() {
            self.error += tr("NVIDIA GPU unreadable. ", "GPU NVIDIA illisible. ");
        }
        if self.read_only {
            return;
        }
        if let Err(rc) = self.cpu_limiter.apply(cpu_mhz) {
            self.error += &format!("{} {rc}. ", tr("CPU throttling: error", "Bridage CPU : erreur"));
        }
        if !self.gpu_present {
            return;
        }
        match self.gpu_limiter.apply(gpu_mhz, self.gpu.max) {
            Err(gpu::NEED_ADMIN) => self.error += tr("GPU throttling: launch as administrator.", "Bridage GPU : lancer en administrateur."),
            Err(rc) => self.error += &format!("{} {rc}.", tr("GPU throttling: error", "Bridage GPU : erreur")),
            Ok(()) => {}
        }
    }

    fn remember(&mut self) {
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        let value = |t: Option<f64>| t.map_or(f32::NAN, |t| t as f32);
        self.history.push_back(Sample {
            cpu_temp: value(self.cpu_temp),
            gpu_temp: value(self.gpu_temp),
            cpu_mhz: self.cpu.level as f32,
            gpu_mhz: if self.gpu_present { self.gpu.level as f32 } else { f32::NAN },
        });
    }

    fn write_log(&mut self) {
        let Some(f) = &mut self.log else { return };
        let show = |t: Option<f64>| t.map_or(String::new(), |t| format!("{t:.1}"));
        let line = writeln!(f, "{},{},{},{},{},{}", self.ticks, show(self.cpu_temp), self.cpu.level,
            show(self.gpu_temp), self.gpu.level, self.detector.active as u8);
        if line.is_err() {
            self.log = None; // disque plein : on continue sans journal
        }
    }

    pub fn stop(&mut self) {
        if self.read_only {
            return;
        }
        self.cpu_limiter.restore();
        self.gpu_limiter.restore();
    }
}

fn open_log() -> Option<File> {
    let folder = config::folder()?;
    std::fs::create_dir_all(&folder).ok()?;
    let mut f = File::create(folder.join("journal.csv")).ok()?;
    writeln!(f, "second,cpu_temp,cpu_mhz,gpu_temp,gpu_mhz,game").ok()?;
    Some(f)
}
