//! Boucle de contrôle : une lecture et un ajustement par seconde.
use crate::{cpu, extras::{self, SsdTemp}, gpu, regulator::Regulator};

const SSD_PERIOD: u32 = 10; // secondes : un SSD chauffe lentement

pub struct Engine {
    cpu_sensor: cpu::Sensor,
    gpu_sensor: gpu::Sensor,
    cpu_limiter: cpu::Limiter,
    gpu_limiter: gpu::Limiter,
    ssd_sensor: extras::Ssd,
    power_sensor: extras::CpuPower,
    battery_sensor: extras::Battery,
    ticks: u32,
    read_only: bool,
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
}

impl Engine {
    pub fn new(limit: f64, read_only: bool) -> Self {
        Self {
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
            // 99 % : le turbo Intel, cause des pics brutaux, reste coupé.
            cpu: Regulator::new(30, 99, 60, 3, limit),
            // La RTX 2070 Super ne descend pas sous ~1065 MHz en charge.
            gpu: Regulator::new(1050, gpu::max_clock(), 1200, 45, limit),
            cpu_temp: None,
            gpu_temp: None,
            cpu_peak: 0.0,
            gpu_peak: 0.0,
            error: String::new(),
        }
    }

    /// Informations d'affichage, lues seulement quand la fenêtre est ouverte.
    pub fn refresh_details(&mut self) {
        self.cpu_watts = self.power_sensor.read();
        self.memory = extras::memory();
        self.battery = self.battery_sensor.describe();
    }

    pub fn tick(&mut self) {
        if self.ticks % SSD_PERIOD == 0 {
            self.ssd = self.ssd_sensor.read();
            self.ssd_peak = self.ssd_peak.max(self.ssd.map_or(0.0, |s| s.temp));
        }
        self.ticks = self.ticks.wrapping_add(1);
        self.cpu_temp = self.cpu_sensor.read();
        self.gpu_temp = self.gpu_sensor.read();
        self.cpu_peak = self.cpu_peak.max(self.cpu_temp.unwrap_or(0.0));
        self.gpu_peak = self.gpu_peak.max(self.gpu_temp.unwrap_or(0.0));
        let (percent, mhz) = (self.cpu.update(self.cpu_temp), self.gpu.update(self.gpu_temp));

        self.error.clear();
        if self.cpu_temp.is_none() {
            self.error += "Capteur CPU illisible : bridage prudent. ";
        }
        if self.gpu_temp.is_none() {
            self.error += "GPU NVIDIA illisible. ";
        }
        if self.read_only {
            return;
        }
        if let Err(rc) = self.cpu_limiter.apply(percent) {
            self.error += &format!("Bridage CPU : erreur {rc}. ");
        }
        match self.gpu_limiter.apply(mhz, self.gpu.max) {
            Err(gpu::NEED_ADMIN) => self.error += "Bridage GPU : lancer en administrateur.",
            Err(rc) => self.error += &format!("Bridage GPU : erreur {rc}."),
            Ok(()) => {}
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
