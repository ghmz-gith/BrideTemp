//! Matériel surveillé sans être bridé : SSD, watts du CPU, RAM, batterie.
use crate::perf::Counter;
use std::{fs::{File, OpenOptions}, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, ptr::null_mut, time::Instant};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::System::Power::{CallNtPowerInformation, SystemBatteryState, SYSTEM_BATTERY_STATE};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::IO::DeviceIoControl;

fn ioctl(device: &File, code: u32, input: &[u8], output: &mut [u8]) -> Option<usize> {
    let mut n = 0;
    // SAFETY : les tailles transmises sont celles des tranches.
    let ok = unsafe {
        DeviceIoControl(device.as_raw_handle() as _, code, input.as_ptr().cast(), input.len() as u32,
            output.as_mut_ptr().cast(), output.len() as u32, &mut n, null_mut())
    };
    (ok != 0).then_some(n as usize)
}

fn u32_at(b: &[u8], i: usize) -> u32 { u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) }
fn i16_at(b: &[u8], i: usize) -> i16 { i16::from_le_bytes([b[i], b[i + 1]]) }

// ---------------------------------------------------------------- SSD
#[derive(Clone, Copy, Debug)]
pub struct SsdTemp {
    pub temp: f64,
    pub warning: f64, // seuil fixé par le constructeur
    drive: u32,
}

const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x2D1400;

/// Seuls les disques qui publient leur température (un volume RAID la masque).
pub struct Ssd {
    drives: Vec<(u32, String)>, // numéro et modèle
}

impl Ssd {
    pub fn new() -> Self {
        Self { drives: (0..8).filter(|d| Self::query(*d).is_some()).map(|d| (d, Self::model(d).unwrap_or_default())).collect() }
    }

    /// Le disque le plus proche de son seuil d'alerte.
    pub fn read(&self) -> Option<SsdTemp> {
        self.drives.iter().filter_map(|(d, _)| Self::query(*d)).max_by(|a, b| (a.temp - a.warning).total_cmp(&(b.temp - b.warning)))
    }

    /// Modèle du disque dont la température est affichée.
    pub fn name(&self, t: Option<SsdTemp>) -> &str {
        t.and_then(|t| self.drives.iter().find(|(d, _)| *d == t.drive)).map_or("", |(_, name)| name)
    }

    fn model(drive: u32) -> Option<String> {
        let f = OpenOptions::new().access_mode(0).share_mode(3).open(format!(r"\\.\PhysicalDrive{drive}")).ok()?;
        let mut b = [0u8; 1024];
        let n = ioctl(&f, IOCTL_STORAGE_QUERY_PROPERTY, &[0u8; 12], &mut b)?;
        // STORAGE_DEVICE_DESCRIPTOR : position du modèle en 16, texte terminé par zéro. Le numéro de série n'est pas lu.
        let start = u32_at(&b, 16) as usize;
        let raw = b.get(start..n).filter(|_| start > 0)?.split(|c| *c == 0).next()?;
        Some(String::from_utf8_lossy(raw).trim().into())
    }

    fn query(drive: u32) -> Option<SsdTemp> {
        const STORAGE_DEVICE_TEMPERATURE_PROPERTY: u8 = 52;
        // Accès 0 : interroge le pilote sans ouvrir le contenu du disque.
        let f = OpenOptions::new().access_mode(0).share_mode(3).open(format!(r"\\.\PhysicalDrive{drive}")).ok()?;
        let (mut input, mut b) = ([0u8; 12], [0u8; 512]);
        input[0] = STORAGE_DEVICE_TEMPERATURE_PROPERTY;
        let n = ioctl(&f, IOCTL_STORAGE_QUERY_PROPERTY, &input, &mut b)?;
        // STORAGE_TEMPERATURE_DATA_DESCRIPTOR : seuil en 10, nombre de sondes en 12, sondes de 16 octets dès 24.
        let temp = (0..i16_at(&b, 12).clamp(0, 16) as usize)
            .map(|i| 24 + 16 * i)
            .filter(|p| p + 16 <= n)
            .map(|p| i16_at(&b, p + 2))
            .filter(|t| (1..150).contains(t))
            .max()?;
        let warning = Some(i16_at(&b, 10)).filter(|w| (40..120).contains(w)).unwrap_or(75);
        Some(SsdTemp { temp: temp as f64, warning: warning as f64, drive })
    }
}

// ---------------------------------------------------------------- Watts du CPU
const ENERGY_METER: GUID = GUID::from_u128(0x06ebf20d_17fb_4338_a08d_7a99f17ca678);
const ENERGY: u32 = 2; // énergie cumulée, en picowattheures (le compteur "Power" de Windows, lui, est faux d'un facteur 3,6)

pub struct CpuPower {
    counter: Counter,
    last: Option<(Instant, u64)>,
}

impl CpuPower {
    pub fn new() -> Self {
        Self { counter: Counter::new(ENERGY_METER, ENERGY), last: None }
    }

    /// Puissance moyenne depuis la lecture précédente.
    pub fn read(&mut self) -> Option<f64> {
        let now = Instant::now();
        let energy = self.counter.read()?.into_iter().find(|(name, _)| name.ends_with("_PKG"))?.1;
        let (t, e) = self.last.replace((now, energy))?;
        let seconds = (now - t).as_secs_f64();
        let watts = energy.checked_sub(e)? as f64 * 3600e-12 / seconds;
        (seconds > 0.2 && seconds < 5.0 && watts < 500.0).then_some(watts)
    }
}

// ---------------------------------------------------------------- RAM
/// (utilisée, totale) en Go.
pub fn memory() -> Option<(f64, f64)> {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then(|| (gb(m.ullTotalPhys - m.ullAvailPhys), gb(m.ullTotalPhys)))
}

// ---------------------------------------------------------------- Batterie
#[derive(Debug)]
pub struct Battery {
    design: u32, // capacité neuve, en mWh
    cycles: u32,
    pub name: String,
}

impl Battery {
    /// La capacité d'origine ne change pas : une seule lecture au démarrage.
    pub fn new() -> Self {
        Self::query().unwrap_or(Self { design: 0, cycles: 0, name: String::new() })
    }

    fn query() -> Option<Self> {
        const GUID_DEVICE_BATTERY: GUID = GUID::from_u128(0x72631e54_78a4_11d0_bcf7_00aa00b7b32a);
        const IOCTL_BATTERY_QUERY_TAG: u32 = 0x294040;
        const IOCTL_BATTERY_QUERY_INFORMATION: u32 = 0x294044;
        let mut list = [0u16; 512];
        // SAFETY : la taille transmise est celle du tampon.
        let rc = unsafe {
            CM_Get_Device_Interface_ListW(&GUID_DEVICE_BATTERY, std::ptr::null(), list.as_mut_ptr(), list.len() as u32,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT)
        };
        if rc != CR_SUCCESS {
            return None;
        }
        let path = String::from_utf16_lossy(list.split(|c| *c == 0).next()?);
        let f = OpenOptions::new().read(true).write(true).open(path).ok()?;
        let mut tag = [0u8; 4];
        ioctl(&f, IOCTL_BATTERY_QUERY_TAG, &[0; 4], &mut tag)?;
        // BATTERY_QUERY_INFORMATION { étiquette, BatteryInformation = 0, 0 }
        let mut input = [0u8; 12];
        input[..4].copy_from_slice(&tag);
        // Niveaux 6 (fabricant) et 4 (modèle) : textes UTF-16.
        let text = |level: u8| {
            let (mut q, mut b) = (input, [0u8; 128]);
            q[4] = level;
            let n = ioctl(&f, IOCTL_BATTERY_QUERY_INFORMATION, &q, &mut b).unwrap_or(0);
            crate::names::text(&b[..n].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
        };
        let name = format!("{} {}", text(6), text(4)).trim().to_string();
        let mut b = [0u8; 36];
        (ioctl(&f, IOCTL_BATTERY_QUERY_INFORMATION, &input, &mut b)? == 36)
            .then(|| Self { design: u32_at(&b, 12), cycles: u32_at(&b, 32), name })
    }

    pub fn describe(&self) -> Option<String> {
        // SAFETY : structure d'entiers, dont la taille exacte est transmise.
        let s = unsafe {
            let mut s: SYSTEM_BATTERY_STATE = std::mem::zeroed();
            let rc = CallNtPowerInformation(SystemBatteryState, std::ptr::null(), 0, (&raw mut s).cast(), size_of_val(&s) as u32);
            if rc != 0 { return None }
            s
        };
        if s.MaxCapacity == 0 {
            return None;
        }
        let mut text = format!("{:.0} %", 100.0 * s.RemainingCapacity as f64 / s.MaxCapacity as f64);
        if self.design > s.MaxCapacity {
            text += &format!(", {} {:.0} %", crate::lang::tr("wear", "usure"), 100.0 - 100.0 * s.MaxCapacity as f64 / self.design as f64);
        }
        if self.cycles > 0 {
            text += &format!(", {} cycles", self.cycles);
        }
        Some(text)
    }
}
