//! Noms du processeur et des barrettes de RAM, lus une seule fois au démarrage.
use crate::lang;
use std::ptr::null_mut;
use windows_sys::Win32::System::{Registry::*, SystemInformation::GetSystemFirmwareTable};

pub fn cpu() -> String {
    let mut b = [0u16; 128];
    let mut size = size_of_val(&b) as u32;
    let path = crate::ui::wide("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
    let name = crate::ui::wide("ProcessorNameString");
    // SAFETY : la taille transmise est celle du tampon.
    let rc = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, path.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr().cast(), &mut size)
    };
    if rc != 0 { String::new() } else { clean_cpu(&text(&b)) }
}

/// UTF-16 terminé par zéro.
pub fn text(b: &[u16]) -> String {
    String::from_utf16_lossy(b.split(|c| *c == 0).next().unwrap_or(&[])).trim().into()
}

/// "Intel(R) Core(TM) i7-10875H CPU @ 2.30GHz" devient "Intel Core i7-10875H".
fn clean_cpu(raw: &str) -> String {
    let short = raw.split('@').next().unwrap_or("").replace("(R)", "").replace("(TM)", "");
    short.split_whitespace().filter(|w| *w != "CPU").collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ram {
    sticks: Vec<u32>, // taille de chaque barrette, en Mo
    kind: &'static str,
    speed: u16,
}

impl Ram {
    pub fn read() -> Self {
        const RSMB: u32 = u32::from_be_bytes(*b"RSMB");
        // SAFETY : premier appel sans tampon pour connaître la taille, second avec un tampon de cette taille.
        let table = unsafe {
            let mut b = vec![0u8; GetSystemFirmwareTable(RSMB, 0, null_mut(), 0) as usize];
            let n = GetSystemFirmwareTable(RSMB, 0, b.as_mut_ptr(), b.len() as u32) as usize;
            b.truncate(n);
            b
        };
        Self::parse(table.get(8..).unwrap_or(&[]))
    }

    /// Structures SMBIOS de type 17 : une par emplacement de barrette.
    fn parse(mut t: &[u8]) -> Self {
        let mut ram = Self::default();
        while t.len() >= 4 && t[1] >= 4 && t.len() >= t[1] as usize && t[0] != 127 {
            let len = t[1] as usize;
            let s = &t[..len];
            let word = |i: usize| s.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
            if s[0] == 17 {
                let mb = match word(12) {
                    0 | 0xFFFF => 0, // emplacement vide ou inconnu
                    0x7FFF => s.get(28..32).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) & 0x7FFF_FFFF),
                    kb if kb & 0x8000 != 0 => 0, // moins de 1 Mo : pas une barrette de RAM
                    mb => mb as u32,
                };
                if mb > 0 {
                    ram.sticks.push(mb);
                    ram.kind = match s.get(18) {
                        Some(24) => "DDR3",
                        Some(26) => "DDR4",
                        Some(29) => "LPDDR3",
                        Some(30) => "LPDDR4",
                        Some(34) => "DDR5",
                        Some(35) => "LPDDR5",
                        _ => "",
                    };
                    // Vitesse réelle si elle est connue, sinon celle de la barrette.
                    ram.speed = Some(word(32)).filter(|v| *v > 0).unwrap_or(word(21));
                }
            }
            // Les textes suivent la structure et finissent par deux zéros.
            let end = t[len..].windows(2).position(|w| w == [0, 0]).map_or(t.len(), |p| len + p + 2);
            t = &t[end..];
        }
        ram
    }

    pub fn describe(&self) -> String {
        let Some(first) = self.sticks.first() else { return String::new() };
        let gb = |mb: u32| format!("{} {}", mb / 1024, lang::tr("GB", "Go"));
        let mut s = if self.sticks.iter().all(|m| m == first) {
            format!("{} × {}", self.sticks.len(), gb(*first))
        } else {
            self.sticks.iter().map(|m| gb(*m)).collect::<Vec<_>>().join(" + ")
        };
        if !self.kind.is_empty() {
            s += &format!(" {}", self.kind);
        }
        if self.speed > 0 && self.speed != 0xFFFF {
            s += &format!(" {} MT/s", self.speed);
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nom_du_processeur_raccourci() {
        assert_eq!(clean_cpu("Intel(R) Core(TM) i7-10875H CPU @ 2.30GHz"), "Intel Core i7-10875H");
        assert_eq!(clean_cpu("13th Gen Intel(R) Core(TM) i9-13980HX"), "13th Gen Intel Core i9-13980HX");
        assert_eq!(clean_cpu(""), "");
    }

    #[test]
    fn barrettes_lues_et_emplacement_vide_ignore() {
        let stick = |mb: u16| {
            let mut s = vec![0u8; 34];
            (s[0], s[1], s[18]) = (17, 34, 26);
            s[12..14].copy_from_slice(&mb.to_le_bytes());
            s[32..34].copy_from_slice(&2933u16.to_le_bytes());
            s.extend(b"Slot A\0Vendor\0\0");
            s
        };
        let table = [stick(16384), stick(0), stick(16384), vec![127, 4, 0, 0, 0, 0]].concat();
        assert_eq!(Ram::parse(&table), Ram { sticks: vec![16384; 2], kind: "DDR4", speed: 2933 });
        assert_eq!(Ram::parse(&table[..20]).sticks, []); // table coupée : pas de plantage
        assert_eq!(Ram::parse(&[]), Ram::default());
    }
}
