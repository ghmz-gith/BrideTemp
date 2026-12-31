//! GPU : température par Windows (D3DKMT), plafond de fréquence par NVML.
//! NVML garde ~19 Mo dans le processus, même déchargée : elle vit donc dans un processus à part,
//! "BrideTemp.exe --gpu", ouvert seulement quand la carte est bridée. La version 2 en relançait un à
//! chaque réglage et l'attendait. Ici rien n'attend le pilote, et si BrideTemp s'arrête
//! brutalement, l'assistant s'en aperçoit et rend sa fréquence normale à la carte.
use std::{ffi::c_void, io::{BufRead, Write}, mem::{transmute, zeroed}, process::{Child, ChildStdin, Command, Stdio}, ptr::null_mut};
use std::{sync::{atomic::{AtomicI32, Ordering}, Arc}, thread, time::{Duration, Instant}};
use windows_sys::Wdk::Graphics::Direct3D::*;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

pub const NEED_ADMIN: i32 = 4;

// ---------------------------------------------------------------- Température
pub struct Sensor {
    adapter: u32,
    pub name: String,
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
        Self { adapter: 0, name: String::new() }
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
            let name = query::<D3DKMT_ADAPTERREGISTRYINFO>(a.hAdapter, KMTQAITYPE_ADAPTERREGISTRYINFO).map(|r| {
                let name = r.AdapterString;
                crate::names::text(&name)
            });
            if let Some(name) = name.filter(|n| n.contains("NVIDIA") && self.adapter == 0) {
                (self.adapter, self.name) = (a.hAdapter, name);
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

// ---------------------------------------------------------------- Assistant NVML
type Dev = *mut c_void;
const NOT_FOUND: i32 = 999;

struct Nvml {
    dev: Dev,
    max_clock: unsafe extern "C" fn(Dev, i32, *mut u32) -> i32,
    lock: unsafe extern "C" fn(Dev, u32, u32) -> i32,
    reset: unsafe extern "C" fn(Dev) -> i32,
}

impl Nvml {
    fn open() -> Result<Self, i32> {
        let name: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
        // SAFETY : signatures conformes à nvml.h ; chaque fonction est vérifiée avant usage.
        unsafe {
            let m = LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if m.is_null() {
                return Err(NOT_FOUND);
            }
            macro_rules! load {
                ($name:literal, $t:ty) => {
                    match GetProcAddress(m, $name.as_ptr().cast()) {
                        Some(f) => transmute::<unsafe extern "system" fn() -> isize, $t>(f),
                        None => return Err(NOT_FOUND),
                    }
                };
            }
            let init = load!(c"nvmlInit_v2", unsafe extern "C" fn() -> i32);
            let handle = load!(c"nvmlDeviceGetHandleByIndex_v2", unsafe extern "C" fn(u32, *mut Dev) -> i32);
            let max_clock = load!(c"nvmlDeviceGetMaxClockInfo", unsafe extern "C" fn(Dev, i32, *mut u32) -> i32);
            let lock = load!(c"nvmlDeviceSetGpuLockedClocks", unsafe extern "C" fn(Dev, u32, u32) -> i32);
            let reset = load!(c"nvmlDeviceResetGpuLockedClocks", unsafe extern "C" fn(Dev) -> i32);
            let mut dev = null_mut();
            for rc in [init(), handle(0, &mut dev)] {
                if rc != 0 {
                    return Err(rc);
                }
            }
            Ok(Self { dev, max_clock, lock, reset })
        }
    }

    /// 0 : retour à la normale ; sinon plafond en MHz.
    fn set(&self, mhz: u32) -> i32 {
        unsafe { if mhz == 0 { (self.reset)(self.dev) } else { (self.lock)(self.dev, 210, mhz) } }
    }
}

/// "--gpu-max" : renvoie la fréquence maximale de la carte, 0 si elle est inconnue.
pub fn max_clock_code() -> i32 {
    let mut mhz = 0;
    Nvml::open().map_or(0, |n| if unsafe { (n.max_clock)(n.dev, 0, &mut mhz) } == 0 { mhz as i32 } else { 0 })
}

/// "--gpu" : lit une fréquence par ligne, répond le code NVML. Entrée fermée : la carte est libérée.
pub fn helper() -> i32 {
    let nvml = match Nvml::open() {
        Ok(n) => n,
        Err(rc) => {
            println!("{rc}");
            return rc;
        }
    };
    let mut locked = false;
    for line in std::io::stdin().lock().lines() {
        let Some(mhz) = line.ok().and_then(|l| l.trim().parse().ok()) else { break };
        locked |= mhz > 0;
        println!("{}", nvml.set(mhz));
    }
    if locked { nvml.set(0) } else { 0 }
}

/// None : pas de carte NVIDIA utilisable.
pub fn max_clock() -> Option<i32> {
    let mut child = Command::new(std::env::current_exe().ok()?).arg("--gpu-max").spawn().ok()?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        match child.try_wait() {
            Ok(Some(s)) => return s.code().filter(|c| (600..=6000).contains(c)),
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(_) => return None,
        }
    }
    let _ = child.kill();
    None
}

// ---------------------------------------------------------------- Bridage
struct Helper {
    child: Child,
    input: ChildStdin,
    result: Arc<AtomicI32>,
}

impl Helper {
    fn start() -> std::io::Result<Self> {
        let mut child =
            Command::new(std::env::current_exe()?).arg("--gpu").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let input = child.stdin.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let output = child.stdout.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let result = Arc::new(AtomicI32::new(0));
        let shared = result.clone();
        thread::spawn(move || {
            for line in std::io::BufReader::new(output).lines().map_while(Result::ok) {
                shared.store(line.trim().parse().unwrap_or(998), Ordering::Relaxed);
            }
        });
        Ok(Self { child, input, result })
    }
}

const STEP: i32 = 45; // MHz : en dessous, un changement ne vaut pas une commande au pilote
const PERIOD: u32 = 2; // secondes entre deux commandes
const REFRESH: u32 = 60; // réapplique un plafond actif (sortie de veille, redémarrage du pilote)

/// Quelle commande envoyer, et quand. Séparé du pilote pour être testé.
struct Plan {
    applied: i32, // 0 : carte libre, -1 : état inconnu
    age: u32,
}

impl Default for Plan {
    /// Au démarrage, une remise à zéro efface un plafond laissé par un arrêt brutal.
    fn default() -> Self {
        Self { applied: -1, age: 0 }
    }
}

impl Plan {
    fn next(&mut self, mhz: i32, max: i32) -> Option<i32> {
        self.age += 1;
        let want = if mhz >= max { 0 } else { mhz };
        let changed = (want == 0) != (self.applied == 0) || (want - self.applied).abs() >= STEP;
        let refresh = want != 0 && self.age >= REFRESH;
        if !(changed && self.age >= PERIOD || refresh) {
            return None;
        }
        (self.applied, self.age) = (want, 0);
        Some(want)
    }
}

pub struct Limiter {
    helper: Option<Helper>,
    plan: Plan,
}

impl Limiter {
    pub fn new() -> Self {
        Self { helper: None, plan: Plan::default() }
    }

    /// N'attend jamais le pilote : l'erreur éventuelle est celle de la commande précédente.
    pub fn apply(&mut self, mhz: i32, max: i32) -> Result<(), i32> {
        if let Some(command) = self.plan.next(mhz, max) {
            if self.helper.is_none() {
                self.helper = Helper::start().ok();
            }
            let sent = self.helper.as_mut().is_some_and(|h| writeln!(h.input, "{command}").is_ok());
            if !sent {
                let rc = self.last_error().unwrap_or(998);
                self.helper = None; // nouvel essai au prochain changement
                self.plan = Plan::default();
                return Err(rc);
            }
        } else if self.plan.applied == 0 && self.plan.age > REFRESH {
            self.close(); // carte libre depuis une minute : on rend les 19 Mo
        }
        self.last_error().map_or(Ok(()), Err)
    }

    fn last_error(&self) -> Option<i32> {
        self.helper.as_ref().map(|h| h.result.load(Ordering::Relaxed)).filter(|rc| *rc != 0)
    }

    fn close(&mut self) {
        let Some(Helper { mut child, input, .. }) = self.helper.take() else { return };
        drop(input); // l'assistant libère la carte puis s'arrête
        for _ in 0..200 {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn restore(&mut self) {
        self.close();
        self.plan = Plan::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peu_de_commandes_au_pilote() {
        let mut p = Plan::default();
        assert_eq!(p.next(2100, 2100), None);
        assert_eq!(p.next(2100, 2100), Some(0)); // remise à zéro du démarrage
        assert_eq!(p.next(2100, 2100), None); // carte libre : rien à faire
        assert_eq!(p.next(2000, 2100), Some(2000));
        assert_eq!(p.next(1900, 2100), None); // trop tôt
        assert_eq!(p.next(1900, 2100), Some(1900));
        for _ in 0..59 {
            assert_eq!(p.next(1880, 2100), None); // trop peu
        }
        assert_eq!(p.next(1880, 2100), Some(1880)); // rappel après une minute
        p.next(2100, 2100);
        assert_eq!(p.next(2100, 2100), Some(0));
    }
}
