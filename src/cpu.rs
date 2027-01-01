//! CPU : température par le compteur thermique de Windows, bridage par le mode d'alimentation.
use crate::perf::Counter;
use std::{fs, path::PathBuf, ptr::null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::System::Power::*;

// ---------------------------------------------------------------- Température
/// Compteur "Thermal Zone Information".
const THERMAL: GUID = GUID::from_u128(0x52bc5412_dac2_449c_8bc2_96443888fe6b);
const HIGH_PRECISION_TEMPERATURE: u32 = 3; // en dixièmes de kelvin

pub struct Sensor {
    counter: Counter,
}

impl Sensor {
    pub fn new() -> Self {
        Self { counter: Counter::new(THERMAL, HIGH_PRECISION_TEMPERATURE) }
    }

    pub fn read(&mut self) -> Option<f64> {
        let hottest = self.counter.read()?.into_iter().map(|(_, v)| v).max()?;
        Some(hottest as f64 / 10.0 - 273.15).filter(|t| *t > 5.0 && *t < 130.0)
    }
}
// ---------------------------------------------------------------- Fréquences du processeur
/// Fréquence de base, donnée par Windows.
pub fn base_clock() -> i32 {
    use windows_sys::Win32::System::Registry::*;
    let (mut mhz, mut size) = (0u32, 4u32);
    let path = crate::ui::wide("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
    let name = crate::ui::wide("~MHz");
    // SAFETY : chaînes terminées par zéro, tampon de 4 octets dont la taille est transmise.
    unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, path.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&raw mut mhz).cast(), &mut size)
    };
    if (500..=7000).contains(&mhz) { mhz as i32 } else { 2000 }
}

/// Turbo maximal : annoncé par le processeur, sinon noté par Windows au démarrage, sinon estimé.
/// Trop bas, il coûte cher : arrivé à ce maximum, le plafond est retiré et la température bondit.
pub fn turbo_clock(base: i32) -> i32 {
    static TURBO: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    let known = |mhz: &i32| (base..=7000).contains(mhz);
    *TURBO.get_or_init(|| Some(cpuid_turbo()).filter(known).or_else(|| logged_turbo().filter(known)).unwrap_or(base * 9 / 4))
}

/// Événement 55 du noyau, écrit à chaque démarrage pour chaque cœur. Le CPUID vaut 0 quand la virtualisation est active.
fn logged_turbo() -> Option<i32> {
    use windows_sys::Win32::System::EventLog::*;
    let channel = crate::ui::wide("System");
    let query = crate::ui::wide("*[System[Provider[@Name='Microsoft-Windows-Kernel-Processor-Power'] and EventID=55]]");
    // SAFETY : les tailles transmises sont celles des tampons ; chaque handle reçu est fermé une fois.
    unsafe {
        let results = EvtQuery(0, channel.as_ptr(), query.as_ptr(), EvtQueryChannelPath | EvtQueryReverseDirection);
        if results == 0 {
            return None;
        }
        let (mut events, mut n) = ([0isize; 64], 0);
        EvtNext(results, events.len() as u32, events.as_mut_ptr(), 2000, 0, &mut n);
        let mut best = None;
        for e in &events[..n as usize] {
            let (mut b, mut used, mut count) = ([0u16; 4096], 0, 0);
            if EvtRender(0, *e, EvtRenderEventXml, size_of_val(&b) as u32, b.as_mut_ptr().cast(), &mut used, &mut count) != 0 {
                best = best.max(turbo_in_event(&crate::names::text(&b)));
            }
            EvtClose(*e);
        }
        EvtClose(results);
        best
    }
}

fn turbo_in_event(xml: &str) -> Option<i32> {
    let value = |name: &str| -> Option<i32> {
        let rest = &xml[xml.find(&format!("'{name}'>"))? + name.len() + 3..];
        rest[..rest.find('<')?].parse().ok()
    };
    value("NominalFrequency")?.checked_mul(value("MaximumPerformancePercent")?).map(|v| v / 100)
}

#[allow(unused_unsafe)] // selon la version de Rust, __cpuid est sûre ou non
fn cpuid_turbo() -> i32 {
    use std::arch::x86_64::__cpuid;
    // SAFETY : la feuille 16h n'est lue que si le processeur la déclare.
    unsafe { if __cpuid(0).eax >= 0x16 { (__cpuid(0x16).ebx & 0xFFFF) as i32 } else { 0 } }
}

// ---------------------------------------------------------------- Bridage
const SUB: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);
/// État maximal, état minimal, fréquence maximale (MHz, 0 = libre), mode du turbo (0 = coupé).
const SETTINGS: [GUID; 4] = [
    GUID::from_u128(0xbc5038f7_23e0_4960_96da_33abaf5935ec),
    GUID::from_u128(0x893dee8e_2bef_41e0_89c6_b55d0929964c),
    GUID::from_u128(0x75b0ae3f_bce0_45a7_8c89_c9611c25e100),
    GUID::from_u128(0xbe337238_0d82_4146_a960_4f3749d470c7),
];
/// Réglage absent sur ce PC, ou non sauvegardé par la version 2 : on n'y touche pas.
const UNKNOWN: u32 = u32::MAX;
const TURBO_ON: u32 = 2;

/// Pour chaque réglage : valeur sur secteur, puis sur batterie.
pub type Values = [u32; 8];

fn check(rc: u32) -> Result<(), u32> {
    if rc == 0 { Ok(()) } else { Err(rc) }
}

pub fn active() -> Result<GUID, u32> {
    let mut p: *mut GUID = null_mut();
    // SAFETY : en cas de succès, Windows alloue p, qu'on libère après copie.
    unsafe {
        check(PowerGetActiveScheme(null_mut(), &mut p))?;
        let g = *p;
        LocalFree(p.cast());
        Ok(g)
    }
}

fn activate(s: &GUID) -> Result<(), u32> {
    check(unsafe { PowerSetActiveScheme(null_mut(), s) })
}

pub fn read(s: &GUID) -> Result<Values, u32> {
    let mut v = [UNKNOWN; 8];
    for (i, setting) in SETTINGS.iter().enumerate() {
        let (mut ac, mut dc) = (0, 0);
        let rc = unsafe {
            check(PowerReadACValueIndex(null_mut(), s, &SUB, setting, &mut ac))
                .and_then(|_| check(PowerReadDCValueIndex(null_mut(), s, &SUB, setting, &mut dc)))
        };
        match rc {
            Ok(()) => (v[2 * i], v[2 * i + 1]) = (ac, dc),
            Err(e) if i < 2 => return Err(e),
            Err(_) => {} // réglage facultatif, absent sur certains PC
        }
    }
    Ok(v)
}

fn write(s: &GUID, v: &Values) -> Result<(), u32> {
    for (i, setting) in SETTINGS.iter().enumerate() {
        unsafe {
            if v[2 * i] != UNKNOWN {
                check(PowerWriteACValueIndex(null_mut(), s, &SUB, setting, v[2 * i]))?;
            }
            if v[2 * i + 1] != UNKNOWN {
                check(PowerWriteDCValueIndex(null_mut(), s, &SUB, setting, v[2 * i + 1]))?;
            }
        }
    }
    Ok(())
}

/// Réglages voulus pour une fréquence autorisée, à partir des réglages d'origine.
fn wanted(origin: &Values, mhz: i32, base: i32, turbo: i32) -> Values {
    let boost = mhz > base;
    let mut v = *origin;
    // Le turbo exige 100 % ; en dessous de la fréquence de base, le plafond en MHz suffit.
    let percent = if boost { 100 } else { 99 };
    (v[0], v[1]) = if boost { (percent, percent) } else { (origin[0].min(percent), origin[1].min(percent)) };
    // Un état minimal à 100 % (mode Performance) annule tout plafond : il faut le baisser aussi.
    (v[2], v[3]) = (origin[2].min(5), origin[3].min(5));
    let cap = if mhz >= turbo { 0 } else { mhz as u32 };
    if origin[4] == UNKNOWN {
        // Pas de plafond en MHz sur ce PC : on revient au pourcentage de la fréquence de base.
        let percent = (mhz * 100 / base).clamp(5, 99) as u32;
        if !boost {
            (v[0], v[1]) = (origin[0].min(percent), origin[1].min(percent));
        }
    } else {
        for i in [4, 5] {
            v[i] = match (origin[i], cap) {
                (0 | UNKNOWN, c) => c,
                (o, 0) => o,
                (o, c) => o.min(c),
            };
        }
    }
    for i in [6, 7] {
        if origin[i] != UNKNOWN {
            v[i] = if !boost { 0 } else if origin[i] == 0 { TURBO_ON } else { origin[i] };
        }
    }
    v
}

fn key(g: &GUID) -> u128 {
    (g.data1 as u128) << 96 | (g.data2 as u128) << 80 | (g.data3 as u128) << 64 | u64::from_be_bytes(g.data4) as u128
}

fn state_file() -> Option<PathBuf> {
    Some(crate::config::folder()?.join("reglages-origine.txt"))
}

/// Une ligne par mode d'alimentation : "guid", puis les 8 valeurs. La version 2 n'en écrivait que 4.
fn parse(text: &str) -> Vec<(u128, Values)> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let id = u128::from_str_radix(&parts.next()?.replace('-', ""), 16).ok()?;
            let mut v: Vec<u32> = parts.map_while(|p| p.parse().ok()).collect();
            if v.len() == 4 {
                v.resize(8, UNKNOWN);
            }
            Some((id, v.try_into().ok()?))
        })
        .collect()
}

fn format(saved: &[(u128, Values)]) -> String {
    saved
        .iter()
        .map(|(id, v)| {
            let h = format!("{id:032x}");
            let values: Vec<String> = v.iter().map(u32::to_string).collect();
            format!("{}-{}-{}-{}-{} {}\n", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..], values.join(" "))
        })
        .collect()
}

/// Réglages d'origine, écrits sur disque AVANT toute modification (reprise après un arrêt brutal).
pub struct Limiter {
    saved: Vec<(u128, Values)>,
    base: i32,
    turbo: i32,
}

impl Limiter {
    pub fn load() -> Self {
        let text = state_file().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        let mut saved = parse(&text);
        // Sauvegarde de la version 2 : elle ne touchait ni aux MHz ni au turbo, on les lit maintenant.
        for (id, v) in &mut saved {
            if let Ok(now) = read(&GUID::from_u128(*id)) {
                for i in 4..8 {
                    if v[i] == UNKNOWN {
                        v[i] = now[i];
                    }
                }
            }
        }
        let base = base_clock();
        Self { saved, base, turbo: turbo_clock(base) }
    }

    fn save(&self) -> std::io::Result<()> {
        let p = state_file().ok_or(std::io::ErrorKind::NotFound)?;
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, format(&self.saved))
    }

    /// N'écrit que si nécessaire ; suit aussi un changement de mode (Armoury Crate, etc.).
    pub fn apply(&mut self, mhz: i32) -> Result<(), u32> {
        let scheme = active()?;
        let now = read(&scheme)?;
        let id = key(&scheme);
        let o = match self.saved.iter().find(|(k, _)| *k == id) {
            Some((_, v)) => *v,
            None => {
                self.saved.push((id, now));
                if self.save().is_err() {
                    self.saved.pop();
                    return Err(29); // rien n'est modifié sans sauvegarde
                }
                now
            }
        };
        // Par pas de 100 MHz : chaque écriture demande à Windows de recharger le mode d'alimentation.
        let want = wanted(&o, if mhz >= self.turbo { mhz } else { mhz / 100 * 100 }, self.base, self.turbo);
        if now == want {
            return Ok(());
        }
        write(&scheme, &want)?;
        activate(&scheme)
    }

    pub fn restore(&mut self) {
        if self.saved.is_empty() {
            return;
        }
        let mut ok = true;
        for (id, v) in &self.saved {
            ok &= write(&GUID::from_u128(*id), v).is_ok();
        }
        if let Ok(s) = active() {
            let _ = activate(&s);
        }
        if ok {
            self.saved.clear();
            if let Some(p) = state_file() {
                let _ = fs::remove_file(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sauvegarde_relue_a_l_identique() {
        let s = vec![(0x27fa6203_3987_4dcc_918d_748559d549ec, [99, 99, 100, 5, 0, 0, 2, 0]), (1, [100, 80, 5, 5, 0, 0, 1, 1])];
        assert!(format(&s).starts_with("27fa6203-3987-4dcc-918d-748559d549ec 99 99 100 5 0 0 2 0\n"));
        assert_eq!(parse(&format(&s)), s);
        assert_eq!(key(&GUID::from_u128(s[0].0)), s[0].0);
        assert!(parse("abc 1 2\nn'importe quoi").is_empty());
    }

    #[test]
    fn sauvegarde_de_la_version_2_acceptee() {
        let v = parse("27fa6203-3987-4dcc-918d-748559d549ec 99 99 100 5\n")[0].1;
        assert_eq!(v, [99, 99, 100, 5, UNKNOWN, UNKNOWN, UNKNOWN, UNKNOWN]);
    }

    #[test]
    fn turbo_lu_dans_l_evenement_de_windows() {
        let xml = "<Data Name='NominalFrequency'>2304</Data><Data Name='MaximumPerformancePercent'>221</Data>";
        assert_eq!(turbo_in_event(xml), Some(5091));
        assert_eq!(turbo_in_event("<Data Name='NominalFrequency'>2304</Data>"), None);
        assert_eq!(turbo_in_event("'NominalFrequency'>abc<"), None);
    }

    #[test]
    fn turbo_seulement_au_dessus_de_la_base() {
        let origin = [99, 99, 100, 5, 0, 0, 0, 0];
        assert_eq!(wanted(&origin, 2300, 2300, 5100), [99, 99, 5, 5, 2300, 2300, 0, 0]);
        assert_eq!(wanted(&origin, 3900, 2300, 5100), [100, 100, 5, 5, 3900, 3900, TURBO_ON, TURBO_ON]);
        assert_eq!(wanted(&origin, 5100, 2300, 5100), [100, 100, 5, 5, 0, 0, TURBO_ON, TURBO_ON]);
    }

    #[test]
    fn sans_plafond_en_mhz_on_garde_le_pourcentage() {
        let origin = [100, 100, 5, 5, UNKNOWN, UNKNOWN, UNKNOWN, UNKNOWN];
        assert_eq!(wanted(&origin, 1150, 2300, 5100)[..2], [50, 50]);
        assert_eq!(wanted(&origin, 1150, 2300, 5100)[4..], origin[4..]);
    }
}
