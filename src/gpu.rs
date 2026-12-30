//! GPU : température par Windows (D3DKMT), plafond de fréquence par NVML.
//! NVML garde ~19 Mo dans le processus, même déchargée : elle ne sert donc que dans un
//! processus éclair, "BrideTemp.exe --gpu <MHz>".
use std::{ffi::c_void, mem::{transmute, zeroed}, process::Command, ptr::null_mut, time::{Duration, Instant}};
use windows_sys::Wdk::Graphics::Direct3D::*;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

pub const NEED_ADMIN: i32 = 4;

// ---------------------------------------------------------------- Température
pub struct Sensor {
    adapter: u32,
}

fn query<T>(adapter: u32, kind: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
    // SAFETY : T est une structure Windows faite d'entiers, dont la taille exacte est transmise.
    unsafe {
        let mut data: T = zeroed();
        let mut q: D3DKMT_QUERYADAPTERINFO = zeroed();
        q.hAdapter = adapter;
        q.Type = kind;
        q.pPrivateDriverData = (&raw mut data).cast();
        q.PrivateDriverDataSize = size_of::<T>() as u32;
        (D3DKMTQueryAdapterInfo(&mut q) == 0).then_some(data)
    }
}

fn close(adapter: u32) {
    unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: adapter }) };
}

impl Sensor {
    pub fn new() -> Self {
        Self { adapter: 0 }
    }

    fn open(&mut self) {
        // SAFETY : le tableau contient bien NumAdapters entrées.
        let (list, n) = unsafe {
            let mut list: [D3DKMT_ADAPTERINFO; 16] = zeroed();
            let mut e = D3DKMT_ENUMADAPTERS2 { NumAdapters: 16, pAdapters: list.as_mut_ptr() };
            if D3DKMTEnumAdapters2(&mut e) != 0 {
                return;
            }
            (list, e.NumAdapters as usize)
        };
        for a in list.iter().take(n) {
            let nvidia = query::<D3DKMT_ADAPTERREGISTRYINFO>(a.hAdapter, KMTQAITYPE_ADAPTERREGISTRYINFO).is_some_and(|r| {
                let name = r.AdapterString;
                String::from_utf16_lossy(&name).contains("NVIDIA")
            });
            if nvidia && self.adapter == 0 {
                self.adapter = a.hAdapter;
            } else {
                close(a.hAdapter);
            }
        }
    }

    pub fn read(&mut self) -> Option<f64> {
        for _ in 0..2 {
            if self.adapter == 0 {
                self.open();
            }
            if self.adapter == 0 {
                return None;
            }
            if let Some(d) = query::<D3DKMT_ADAPTER_PERFDATA>(self.adapter, KMTQAITYPE_ADAPTERPERFDATA) {
                let t = d.Temperature;
                if t > 50 && t < 1300 {
                    return Some(t as f64 / 10.0);
                }
            }
            close(self.adapter); // pilote redémarré ou mis à jour : on se reconnecte
            self.adapter = 0;
        }
        None
    }
}

// ---------------------------------------------------------------- Processus éclair NVML
type Dev = *mut c_void;

/// mhz > 0 : plafond ; 0 : retour à la normale ; -1 : renvoie la fréquence maximale de la carte.
pub fn nvml_helper(mhz: i32) -> i32 {
    let failed = if mhz < 0 { 0 } else { 999 };
    let name: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
    // SAFETY : signatures conformes à nvml.h ; chaque fonction est vérifiée avant usage.
    unsafe {
        let m = LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if m.is_null() {
            return failed;
        }
        macro_rules! load {
            ($name:literal, $t:ty) => {
                match GetProcAddress(m, $name.as_ptr().cast()) {
                    Some(f) => transmute::<unsafe extern "system" fn() -> isize, $t>(f),
                    None => return failed,
                }
            };
        }
        let init = load!(c"nvmlInit_v2", unsafe extern "C" fn() -> i32);
        let handle = load!(c"nvmlDeviceGetHandleByIndex_v2", unsafe extern "C" fn(u32, *mut Dev) -> i32);
        let max_clock = load!(c"nvmlDeviceGetMaxClockInfo", unsafe extern "C" fn(Dev, i32, *mut u32) -> i32);
        let lock = load!(c"nvmlDeviceSetGpuLockedClocks", unsafe extern "C" fn(Dev, u32, u32) -> i32);
        let reset = load!(c"nvmlDeviceResetGpuLockedClocks", unsafe extern "C" fn(Dev) -> i32);

        let mut dev = null_mut();
        let mut rc = init();
        if rc == 0 {
            rc = handle(0, &mut dev);
        }
        if rc != 0 {
            return if mhz < 0 { 0 } else { rc };
        }
        match mhz {
            0 => reset(dev),
            1.. => lock(dev, 210, mhz as u32),
            _ => {
                let mut c = 0;
                if max_clock(dev, 0, &mut c) == 0 { c as i32 } else { 0 }
            }
        }
    }
}

fn run_helper(mhz: i32) -> i32 {
    let Ok(exe) = std::env::current_exe() else { return 998 };
    let Ok(mut child) = Command::new(exe).args(["--gpu", &mhz.to_string()]).spawn() else { return 998 };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        match child.try_wait() {
            Ok(Some(s)) => return s.code().unwrap_or(998),
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => return 998,
        }
    }
    let _ = child.kill();
    997
}

pub fn max_clock() -> i32 {
    match run_helper(-1) {
        c @ 1200..=5000 => c,
        _ => 2100,
    }
}

// ---------------------------------------------------------------- Bridage
pub struct Limiter {
    applied: Option<i32>,
    age: u32,
}

impl Limiter {
    pub fn new() -> Self {
        Self { applied: None, age: 0 }
    }

    pub fn apply(&mut self, mhz: i32, max: i32) -> Result<(), i32> {
        self.age += 1;
        // Un plafond actif est réappliqué chaque minute (sortie de veille, redémarrage du pilote).
        if self.applied == Some(mhz) && (mhz >= max || self.age < 60) {
            return Ok(());
        }
        let rc = run_helper(if mhz >= max { 0 } else { mhz });
        self.applied = (rc == 0).then_some(mhz);
        self.age = 0;
        if rc == 0 { Ok(()) } else { Err(rc) }
    }

    pub fn restore(&mut self) {
        run_helper(0);
        self.applied = None;
    }
}
