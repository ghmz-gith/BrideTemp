//! Mode jeu : repère une application en plein écran. On ne lit que la fenêtre au premier plan :
//! le processus du jeu n'est jamais ouvert, lu ni modifié (anti-triche).
use std::mem::zeroed;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Bureau Windows et navigateurs : une vidéo en plein écran n'est pas un jeu.
const IGNORED: [&str; 7] =
    ["Progman", "WorkerW", "Shell_TrayWnd", "Chrome_WidgetWin_1", "MozillaWindowClass", "Windows.UI.Core.CoreWindow", "BrideTemp"];

const ENTER: u32 = 3; // secondes
const LEAVE: u32 = 15; // un Alt+Tab ne coupe pas le mode jeu

#[derive(Default)]
pub struct Detector {
    pub active: bool,
    count: u32,
}

impl Detector {
    pub fn update(&mut self, full_screen: bool) -> bool {
        self.count = if full_screen == self.active { 0 } else { self.count + 1 };
        if self.count >= if self.active { LEAVE } else { ENTER } {
            self.active = full_screen;
            self.count = 0;
        }
        self.active
    }
}

fn covers(w: &RECT, m: &RECT) -> bool {
    w.left <= m.left && w.top <= m.top && w.right >= m.right && w.bottom >= m.bottom
}

pub fn full_screen() -> bool {
    // SAFETY : appels Win32 en lecture ; les structures sont faites d'entiers.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() || GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION {
            return false;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(window, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        if IGNORED.contains(&String::from_utf16_lossy(&name[..n]).as_str()) {
            return false;
        }
        let mut rect: RECT = zeroed();
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetWindowRect(window, &mut rect) != 0
            && GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info) != 0
            && covers(&rect, &info.rcMonitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_tab_ne_coupe_pas_le_mode_jeu() {
        let mut d = Detector::default();
        assert!(!d.update(true));
        d.update(true);
        assert!(d.update(true));
        for _ in 0..14 {
            assert!(d.update(false));
        }
        assert!(d.update(true));
        for _ in 0..14 {
            d.update(false);
        }
        assert!(!d.update(false));
    }

    #[test]
    fn plein_ecran_seulement() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        assert!(covers(&r(0, 0, 1920, 1080), &r(0, 0, 1920, 1080)));
        assert!(!covers(&r(0, 0, 1920, 1040), &r(0, 0, 1920, 1080)));
    }
}
