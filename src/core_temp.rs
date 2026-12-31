//! Température du processeur lue dans Core Temp, s'il est ouvert : secours quand Windows ne la donne pas.
//! Format public : https://www.alcpu.com/CoreTemp/developers.html
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ};

const SIZE: usize = 2688; // début de CoreTempSharedDataEx, commun à toutes ses versions
const TJ_MAX: usize = 1024;
const CORES: usize = 1536;
const CPUS: usize = 1540;
const TEMPS: usize = 1544;
const FAHRENHEIT: usize = 2684;
const DELTA: usize = 2685; // 1 : la valeur est l'écart avec la température maximale

/// Cœur le plus chaud, en °C. Rouvert à chaque lecture : Core Temp fermé, plus de température.
pub fn read() -> Option<f64> {
    let name = crate::ui::wide("CoreTempMappingObjectEx");
    let mut b = [0u8; SIZE];
    // SAFETY : Windows refuse la vue si la zone fait moins de SIZE octets.
    unsafe {
        let mapping = OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr());
        if mapping.is_null() {
            return None;
        }
        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, SIZE);
        if !view.Value.is_null() {
            std::ptr::copy_nonoverlapping(view.Value.cast::<u8>(), b.as_mut_ptr(), SIZE);
            UnmapViewOfFile(view);
        }
        CloseHandle(mapping);
    }
    hottest(&b)
}

fn hottest(b: &[u8; SIZE]) -> Option<f64> {
    let word = |i: usize| [b[i], b[i + 1], b[i + 2], b[i + 3]];
    let count = |i: usize| u32::from_le_bytes(word(i)) as usize;
    let (cores, cpus) = (count(CORES), count(CPUS));
    if !(1..=256).contains(&cores) || !(1..=128).contains(&cpus) {
        return None;
    }
    (0..(cores * cpus).min(256))
        .map(|i| {
            let t = f32::from_le_bytes(word(TEMPS + 4 * i)) as f64;
            match (b[DELTA] != 0, b[FAHRENHEIT] != 0) {
                (false, false) => t,
                (false, true) => (t - 32.0) / 1.8,
                (true, f) => count(TJ_MAX + 4 * (i / cores)) as f64 - if f { t / 1.8 } else { t },
            }
        })
        .filter(|t| *t > 5.0 && *t < 130.0)
        .max_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(temps: &[f32], fahrenheit: u8, delta: u8) -> [u8; SIZE] {
        let mut b = [0u8; SIZE];
        b[TJ_MAX..TJ_MAX + 4].copy_from_slice(&100u32.to_le_bytes());
        b[CORES..CORES + 4].copy_from_slice(&(temps.len() as u32).to_le_bytes());
        b[CPUS] = 1;
        for (i, t) in temps.iter().enumerate() {
            b[TEMPS + 4 * i..TEMPS + 4 * i + 4].copy_from_slice(&t.to_le_bytes());
        }
        (b[FAHRENHEIT], b[DELTA]) = (fahrenheit, delta);
        b
    }

    #[test]
    fn coeur_le_plus_chaud_dans_toutes_les_unites() {
        assert_eq!(hottest(&data(&[61.0, 74.0, 66.0], 0, 0)), Some(74.0));
        assert_eq!(hottest(&data(&[140.0, 167.0], 1, 0)), Some(75.0));
        assert_eq!(hottest(&data(&[40.0, 25.0], 0, 1)), Some(75.0));
    }

    #[test]
    fn donnees_absurdes_refusees() {
        assert_eq!(hottest(&[0; SIZE]), None);
        assert_eq!(hottest(&[255; SIZE]), None);
        assert_eq!(hottest(&data(&[f32::NAN, 0.0, 900.0], 0, 0)), None);
    }
}
