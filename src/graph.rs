//! Petit graphique des cinq dernières minutes : températures à gauche, fréquences autorisées à droite.
use crate::{engine::{Engine, Sample, HISTORY}, lang::tr, ui::wide};
use std::ptr::null_mut;
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::Controls::DRAWITEMSTRUCT};

/// Tracé trois fois plus grand puis réduit : GDI ne lisse pas les lignes.
const ZOOM: i32 = 3;
// Couleurs au format 0xBBVVRR : bleu et orange, distincts aussi pour les daltoniens.
const CPU: u32 = 0xD6782A;
const GPU: u32 = 0x3468EB;
const GRID: u32 = 0xD9E0E1;
const TEXT: u32 = 0x555555;

struct Panel<'a> {
    left: i32,
    right: i32,
    title: &'a str,
    low: f32,
    high: f32,
    /// Repères horizontaux et leur texte.
    marks: [(f32, String); 2],
    values: [fn(&Sample) -> f32; 2],
}

/// Position verticale d'une valeur, entre le haut et le bas du tracé.
fn height(v: f32, low: f32, high: f32, top: i32, bottom: i32) -> i32 {
    let part = ((v - low) / (high - low)).clamp(0.0, 1.0);
    bottom - ((bottom - top) as f32 * part).round() as i32
}

/// Points d'une courbe, coupée là où la mesure manque. La dernière seconde est tout à droite.
fn lines(values: &[f32], left: i32, right: i32, y: impl Fn(f32) -> i32) -> Vec<Vec<POINT>> {
    let first = HISTORY - values.len().min(HISTORY);
    let mut all = vec![vec![]];
    for (i, v) in values.iter().enumerate() {
        if v.is_finite() {
            let x = left + (right - left) * (first + i) as i32 / (HISTORY as i32 - 1);
            all.last_mut().unwrap().push(POINT { x, y: y(*v) });
        } else if !all.last().unwrap().is_empty() {
            all.push(vec![]);
        }
    }
    all.retain(|l| l.len() > 1);
    all
}

/// `s` convertit une taille à 96 points par pouce en pixels de l'écran.
pub fn draw(d: &DRAWITEMSTRUCT, e: &Engine, font: HFONT, s: impl Fn(i32) -> i32) {
    let (w, h) = (d.rcItem.right, d.rcItem.bottom);
    let samples: Vec<Sample> = e.history.iter().copied().collect();
    let (top, bottom) = (s(24), h - s(18));
    let limit = e.config.cpu_limit as f32;
    let max = e.cpu.max.max(if e.gpu_present { e.gpu.max } else { 0 }) as f32;
    let panels = [
        Panel {
            left: s(30), right: w / 2 - s(8), title: tr("Temperature (°C)", "Température (°C)"), low: 30.0, high: 100.0,
            marks: [(limit, format!("{limit:.0}")), (40.0, "40".into())],
            values: [|x| x.cpu_temp, |x| x.gpu_temp],
        },
        Panel {
            left: w / 2 + s(38), right: w - s(2), title: tr("Allowed clock (GHz)", "Fréquence autorisée (GHz)"), low: 0.0, high: max,
            marks: [(max, format!("{:.1}", max / 1000.0)), (0.0, "0".into())],
            values: [|x| x.cpu_mhz, |x| x.gpu_mhz],
        },
    ];
    // SAFETY : chaque objet GDI créé ici est désélectionné puis détruit avant la fin.
    unsafe {
        let dc = CreateCompatibleDC(d.hDC);
        let bitmap = CreateCompatibleBitmap(d.hDC, w * ZOOM, h * ZOOM);
        if dc.is_null() || bitmap.is_null() {
            DeleteObject(bitmap);
            DeleteDC(dc);
            return;
        }
        let old = SelectObject(dc, bitmap);
        FillRect(dc, &RECT { left: 0, top: 0, right: w * ZOOM, bottom: h * ZOOM }, GetSysColorBrush(COLOR_WINDOW));
        let stroke = |color: u32, width: i32, points: &[POINT]| {
            let pen = CreatePen(PS_SOLID, width, color);
            let before = SelectObject(dc, pen);
            Polyline(dc, points.as_ptr(), points.len() as i32);
            SelectObject(dc, before);
            DeleteObject(pen);
        };
        for p in &panels {
            let (left, right) = (p.left * ZOOM, p.right * ZOOM);
            let y = |v: f32| height(v, p.low, p.high, top * ZOOM, bottom * ZOOM);
            for (v, _) in &p.marks {
                stroke(GRID, s(1) * ZOOM, &[POINT { x: left, y: y(*v) }, POINT { x: right, y: y(*v) }]);
            }
            for (value, color) in p.values.iter().zip([CPU, GPU]).rev() {
                let v: Vec<f32> = samples.iter().map(value).collect();
                for l in lines(&v, left, right, y) {
                    stroke(color, s(2) * ZOOM * 3 / 4, &l);
                }
            }
        }
        SetStretchBltMode(d.hDC, HALFTONE);
        SetBrushOrgEx(d.hDC, 0, 0, null_mut());
        StretchBlt(d.hDC, 0, 0, w, h, dc, 0, 0, w * ZOOM, h * ZOOM, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);

        let before = SelectObject(d.hDC, font);
        SetBkMode(d.hDC, TRANSPARENT as _);
        let write = |text: &str, color: u32, mut r: RECT, format: DRAW_TEXT_FORMAT| {
            SetTextColor(d.hDC, color);
            DrawTextW(d.hDC, wide(text).as_ptr(), -1, &mut r, format | DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER);
        };
        for p in &panels {
            write(p.title, TEXT, RECT { left: p.left, top: 0, right: p.right, bottom: s(18) }, DT_LEFT);
            for (v, text) in &p.marks {
                let y = height(*v, p.low, p.high, top, bottom);
                write(text, TEXT, RECT { left: p.left - s(30), top: y - s(9), right: p.left - s(5), bottom: y + s(9) }, DT_RIGHT);
            }
        }
        // Légende : un trait de couleur devant chaque nom.
        let legend = [("CPU", CPU), ("GPU", GPU)];
        for (i, (name, color)) in legend.into_iter().take(1 + e.gpu_present as usize).enumerate() {
            let x = panels[0].left + i as i32 * s(56);
            let brush = CreateSolidBrush(color);
            FillRect(d.hDC, &RECT { left: x, top: h - s(8), right: x + s(14), bottom: h - s(5) }, brush);
            DeleteObject(brush);
            write(name, TEXT, RECT { left: x + s(19), top: h - s(16), right: x + s(54), bottom: h }, DT_LEFT);
        }
        write(tr("Last 5 minutes", "5 dernières minutes"), TEXT, RECT { left: panels[1].left, top: h - s(16), right: w - s(2), bottom: h }, DT_RIGHT);
        SelectObject(d.hDC, before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valeurs_hors_echelle_gardees_dans_le_cadre() {
        assert_eq!(height(30.0, 30.0, 100.0, 10, 80), 80);
        assert_eq!(height(65.0, 30.0, 100.0, 10, 80), 45);
        assert_eq!(height(150.0, 30.0, 100.0, 10, 80), 10);
        assert_eq!(height(-5.0, 30.0, 100.0, 10, 80), 80);
    }

    #[test]
    fn courbe_coupee_quand_la_mesure_manque() {
        let l = lines(&[1.0, 2.0, f32::NAN, f32::NAN, 3.0, 4.0, 5.0], 0, 299, |v| v as i32);
        assert_eq!(l.iter().map(Vec::len).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(l[1][2].x, 299); // maintenant, à droite
        assert!(lines(&[], 0, 299, |_| 0).is_empty());
        assert!(lines(&[f32::NAN; 400], 0, 299, |_| 0).is_empty());
    }
}
