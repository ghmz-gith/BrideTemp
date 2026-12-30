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
// ---------------------------------------------------------------- Bridage
const SUB: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);
const MAX_STATE: GUID = GUID::from_u128(0xbc5038f7_23e0_4960_96da_33abaf5935ec);
/// Un état minimal à 100 % (mode Performance) annule tout plafond : il faut le baisser aussi.
const MIN_STATE: GUID = GUID::from_u128(0x893dee8e_2bef_41e0_89c6_b55d0929964c);

/// Max secteur, max batterie, min secteur, min batterie.
pub type Values = [u32; 4];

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
    let mut v = [0; 4];
    unsafe {
        check(PowerReadACValueIndex(null_mut(), s, &SUB, &MAX_STATE, &mut v[0]))?;
        check(PowerReadDCValueIndex(null_mut(), s, &SUB, &MAX_STATE, &mut v[1]))?;
        check(PowerReadACValueIndex(null_mut(), s, &SUB, &MIN_STATE, &mut v[2]))?;
        check(PowerReadDCValueIndex(null_mut(), s, &SUB, &MIN_STATE, &mut v[3]))?;
    }
    Ok(v)
}

fn write(s: &GUID, v: &Values) -> Result<(), u32> {
    unsafe {
        check(PowerWriteACValueIndex(null_mut(), s, &SUB, &MAX_STATE, v[0]))?;
        check(PowerWriteDCValueIndex(null_mut(), s, &SUB, &MAX_STATE, v[1]))?;
        check(PowerWriteACValueIndex(null_mut(), s, &SUB, &MIN_STATE, v[2]))?;
        check(PowerWriteDCValueIndex(null_mut(), s, &SUB, &MIN_STATE, v[3]))
    }
}

fn key(g: &GUID) -> u128 {
    (g.data1 as u128) << 96 | (g.data2 as u128) << 80 | (g.data3 as u128) << 64 | u64::from_be_bytes(g.data4) as u128
}

fn state_file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("BrideTemp").join("reglages-origine.txt"))
}

/// Une ligne par mode d'alimentation : "guid max_ac max_dc min_ac min_dc".
fn parse(text: &str) -> Vec<(u128, Values)> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let id = u128::from_str_radix(&parts.next()?.replace('-', ""), 16).ok()?;
            let v: Vec<u32> = parts.map_while(|p| p.parse().ok()).collect();
            Some((id, v.try_into().ok()?))
        })
        .collect()
}

fn format(saved: &[(u128, Values)]) -> String {
    saved
        .iter()
        .map(|(id, v)| {
            let h = format!("{id:032x}");
            format!("{}-{}-{}-{}-{} {} {} {} {}\n", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..], v[0], v[1], v[2], v[3])
        })
        .collect()
}

/// Réglages d'origine, écrits sur disque AVANT toute modification (reprise après un arrêt brutal).
pub struct Limiter {
    saved: Vec<(u128, Values)>,
}

impl Limiter {
    pub fn load() -> Self {
        let text = state_file().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        Self { saved: parse(&text) }
    }

    fn save(&self) -> std::io::Result<()> {
        let p = state_file().ok_or(std::io::ErrorKind::NotFound)?;
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, format(&self.saved))
    }

    /// N'écrit que si nécessaire ; suit aussi un changement de mode (Armoury Crate, etc.).
    pub fn apply(&mut self, percent: i32) -> Result<(), u32> {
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
        let p = percent as u32;
        let want = [o[0].min(p), o[1].min(p), o[2].min(5), o[3].min(5)];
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
        let s = vec![(0x27fa6203_3987_4dcc_918d_748559d549ec, [99, 99, 100, 5]), (1, [100, 80, 5, 5])];
        assert!(format(&s).starts_with("27fa6203-3987-4dcc-918d-748559d549ec 99 99 100 5\n"));
        assert_eq!(parse(&format(&s)), s);
        assert_eq!(key(&GUID::from_u128(s[0].0)), s[0].0);
        assert!(parse("abc 1 2\nn'importe quoi").is_empty());
    }
}
