//! Compteurs de performance Windows, lus par l'API bas niveau : PDH ou WMI coûteraient 7 à 40 Mo.
use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Performance::*;

pub struct Counter {
    set: GUID,
    id: u32,
    query: HANDLE,
}

#[repr(C)]
struct Request {
    id: PERF_COUNTER_IDENTIFIER,
    name: [u16; 4],
}

impl Counter {
    pub const fn new(set: GUID, id: u32) -> Self {
        Self { set, id, query: null_mut() }
    }

    /// Une valeur brute par instance (zone thermique, domaine d'énergie...).
    pub fn read(&mut self) -> Option<Vec<(String, u64)>> {
        let values = self.try_read();
        if values.is_none() {
            self.close(); // nouvelle tentative au prochain passage
        }
        values
    }

    fn open(&mut self) -> bool {
        let size = size_of::<Request>() as u32;
        // SAFETY : la structure ne contient que des entiers, zéro est une valeur valide.
        let mut q: Request = unsafe { std::mem::zeroed() };
        q.id.CounterSetGuid = self.set;
        q.id.Size = size;
        q.id.CounterId = self.id;
        q.id.InstanceId = u32::MAX;
        q.name[0] = b'*' as u16;
        // SAFETY : pointeurs valides pendant l'appel, taille exacte de la requête.
        unsafe {
            if PerfOpenQueryHandle(null(), &mut self.query) != 0 {
                self.query = null_mut();
                return false;
            }
            PerfAddCounters(self.query, (&raw mut q).cast(), size) == 0 && q.id.Status == 0
        }
    }

    fn try_read(&mut self) -> Option<Vec<(String, u64)>> {
        if self.query.is_null() && !self.open() {
            return None;
        }
        let mut buf = [0u64; 512];
        let mut size = 0u32;
        // SAFETY : le tampon est aligné sur 8 octets et sa taille réelle est transmise.
        let rc = unsafe { PerfQueryCounterData(self.query, buf.as_mut_ptr().cast(), size_of_val(&buf) as u32, &mut size) };
        if rc != 0 {
            return None;
        }
        let word = |offset: usize| -> Option<u32> {
            if offset + 4 > size as usize {
                return None;
            }
            let w = *buf.get(offset / 8)?;
            Some(if offset % 8 == 0 { w as u32 } else { (w >> 32) as u32 })
        };
        // En-tête général, en-tête du compteur, puis nom et valeur de chaque instance.
        let counter = size_of::<PERF_DATA_HEADER>();
        if word(4)? == 0 || word(counter)? != 0 || word(counter + 4)? != PERF_MULTIPLE_INSTANCES as u32 {
            return None;
        }
        let multi = counter + size_of::<PERF_COUNTER_HEADER>();
        let mut pos = multi + size_of::<PERF_MULTI_INSTANCES>();
        let mut values = Vec::new();
        for _ in 0..word(multi + 4)? {
            let header = word(pos)? as usize;
            let mut name = Vec::new();
            for offset in (pos + 8..pos + header).step_by(4) {
                let w = word(offset)?;
                name.extend([w as u16, (w >> 16) as u16]);
            }
            name.truncate(name.iter().position(|c| *c == 0).unwrap_or(name.len()));
            pos += header;
            let value = match word(pos)? {
                4 => word(pos + 8)? as u64,
                8 => word(pos + 8)? as u64 | (word(pos + 12)? as u64) << 32,
                _ => return None,
            };
            values.push((String::from_utf16_lossy(&name), value));
            pos += word(pos + 4)? as usize;
        }
        Some(values)
    }

    fn close(&mut self) {
        if !self.query.is_null() {
            unsafe { PerfCloseQueryHandle(self.query) };
            self.query = null_mut();
        }
    }
}
