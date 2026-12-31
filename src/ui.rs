//! Fenêtre Win32 et icône près de l'horloge. Tout tourne sur un seul thread.
use crate::{autostart, config, engine::Engine};
use std::{cell::{Cell, RefCell}, mem::zeroed, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, HiDpi::GetDpiForSystem, Shell::*, WindowsAndMessaging::*},
};

const ID_AUTO: usize = 1;
const ID_QUIT: usize = 2;
const ID_SHOW: usize = 3;
const WM_TRAY: u32 = WM_APP;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn message(owner: HWND, text: &str) {
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide("BrideTemp").as_ptr(), MB_ICONINFORMATION) };
}

/// Affiche la fenêtre de l'instance déjà lancée ; renvoie false si elle est introuvable.
pub fn show_existing() -> bool {
    unsafe {
        let window = FindWindowW(wide("BrideTemp").as_ptr(), null());
        if window.is_null() {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        AllowSetForegroundWindow(pid); // l'autorise à passer au premier plan
        PostMessageW(window, WM_COMMAND, ID_SHOW, 0) != 0
    }
}

struct Ui {
    window: HWND,
    labels: [HWND; 5], // CPU, GPU, SSD, RAM et batterie, état
    auto_start: HWND,
    texts: RefCell<[String; 5]>,
    tip: RefCell<String>,
    has_error: Cell<bool>,
    ssd_hot: Cell<bool>,
    taskbar_created: u32,
    read_only: bool,
    engine: RefCell<Engine>,
}

thread_local! {
    static UI: Cell<Option<&'static Ui>> = const { Cell::new(None) };
}

fn temp(t: Option<f64>) -> String {
    t.map_or("--".into(), |t| format!("{t:.0} °C"))
}

impl Ui {
    fn tray(&self, action: NOTIFY_ICON_MESSAGE) {
        // SAFETY : structure d'entiers et de handles, zéro est valide ; szTip reste terminé par zéro.
        unsafe {
            let mut n: NOTIFYICONDATAW = zeroed();
            n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            n.hWnd = self.window;
            n.uID = 1;
            n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            n.uCallbackMessage = WM_TRAY;
            n.hIcon = LoadIconW(null_mut(), IDI_SHIELD);
            for (dst, src) in n.szTip.iter_mut().take(127).zip(self.tip.borrow().encode_utf16()) {
                *dst = src;
            }
            Shell_NotifyIconW(action, &n);
        }
    }

    fn display(&self) {
        // Les textes sont préparés d'abord : SetWindowText rappelle window_proc,
        // aucun emprunt du moteur ne doit rester ouvert à ce moment-là.
        let (texts, tip) = {
            let e = self.engine.borrow();
            self.has_error.set(!e.error.is_empty());
            let state = if !e.error.is_empty() {
                e.error.clone()
            } else if self.read_only {
                "Read-only: nothing is throttled.".into()
            } else if e.gaming() {
                "Game mode active: turbo allowed while the PC stays cool.".into()
            } else {
                "Throttling active. Closing this window keeps it running near the clock.".into()
            };
            // Pas de notification : la ligne passe simplement en rouge près du seuil du constructeur.
            self.ssd_hot.set(e.ssd.is_some_and(|s| s.temp >= s.warning - 3.0));
            let texts = [
                format!("CPU: {}   (peak {:.0} °C){}\nAllowed frequency: {} MHz", temp(e.cpu_temp), e.cpu_peak,
                    e.cpu_watts.map_or(String::new(), |w| format!("   {w:.0} W")), e.cpu.level),
                if e.gpu_present {
                    format!("GPU: {}   (peak {:.0} °C)\nAllowed frequency: {} MHz", temp(e.gpu_temp), e.gpu_peak, e.gpu.level)
                } else {
                    "GPU: no NVIDIA card\nOnly the CPU is throttled".into()
                },
                e.ssd.map_or("SSD: temperature unavailable".into(), |s| {
                    format!("SSD: {:.0} °C   (peak {:.0} °C)\nManufacturer warning: {:.0} °C", s.temp, e.ssd_peak, s.warning)
                }),
                format!("RAM: {}\nBattery: {}",
                    e.memory.map_or("--".into(), |(used, total)| format!("{used:.1} / {total:.0} GB used")),
                    e.battery.as_deref().unwrap_or("--")),
                state,
            ];
            (texts, format!("BrideTemp - CPU {}, GPU {}, SSD {}", temp(e.cpu_temp), temp(e.gpu_temp), temp(e.ssd.map(|s| s.temp))))
        };
        if self.visible() {
            let old = self.texts.replace(texts.clone());
            for i in 0..texts.len() {
                if old[i] != texts[i] {
                    unsafe { SetWindowTextW(self.labels[i], wide(&texts[i]).as_ptr()) };
                }
            }
        }
        if *self.tip.borrow() != tip {
            self.tip.replace(tip);
            self.tray(NIM_MODIFY);
        }
    }

    fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.window) != 0 && IsIconic(self.window) == 0 }
    }

    fn show(&self) {
        self.engine.borrow_mut().refresh_details();
        unsafe {
            ShowWindow(self.window, SW_SHOWNORMAL);
            SetForegroundWindow(self.window);
        }
        self.display();
    }

    fn toggle_autostart(&self) {
        let on = unsafe { SendMessageW(self.auto_start, BM_GETCHECK, 0, 0) } == BST_CHECKED as isize;
        if !autostart::set(on) {
            let previous = if on { BST_UNCHECKED } else { BST_CHECKED };
            unsafe { SendMessageW(self.auto_start, BM_SETCHECK, previous as usize, 0) };
            message(self.window, "Unable to modify auto-start.");
        }
    }

    fn menu(&self) {
        unsafe {
            let mut p: POINT = zeroed();
            GetCursorPos(&mut p);
            let menu = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING, ID_SHOW, wide("Show").as_ptr());
            AppendMenuW(menu, MF_STRING, ID_QUIT, wide("Stop throttling and quit").as_ptr());
            SetForegroundWindow(self.window);
            TrackPopupMenu(menu, TPM_RIGHTBUTTON, p.x, p.y, 0, self.window, null());
            DestroyMenu(menu);
        }
    }

    /// Renvoie `None` pour laisser Windows traiter le message.
    fn handle(&self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match msg {
            _ if msg == self.taskbar_created && msg != 0 => self.tray(NIM_ADD), // explorateur redémarré
            WM_TIMER => {
                {
                    let mut e = self.engine.borrow_mut();
                    e.tick();
                    if self.visible() {
                        e.refresh_details();
                    }
                }
                self.display();
            }
            WM_CTLCOLORSTATIC => unsafe {
                SetBkMode(w as HDC, TRANSPARENT as _);
                // Couleurs au format 0xBBVVRR : rouge brique ou vert foncé.
                let state = l as HWND == self.labels[4];
                if state && self.has_error.get() || l as HWND == self.labels[2] && self.ssd_hot.get() {
                    SetTextColor(w as HDC, 0x2222B2);
                } else if state {
                    SetTextColor(w as HDC, 0x006400);
                }
                return Some(GetSysColorBrush(COLOR_WINDOW) as LRESULT);
            },
            WM_COMMAND => match w & 0xFFFF {
                ID_AUTO => self.toggle_autostart(),
                ID_QUIT => unsafe {
                    DestroyWindow(self.window);
                },
                ID_SHOW => self.show(),
                _ => {}
            },
            WM_TRAY => match l as u32 {
                WM_LBUTTONDBLCLK => self.show(),
                WM_RBUTTONUP => self.menu(),
                _ => {}
            },
            WM_CLOSE => unsafe {
                ShowWindow(self.window, SW_HIDE);
            },
            WM_ENDSESSION => {
                if w != 0 {
                    self.engine.borrow_mut().stop();
                }
            }
            WM_DESTROY => {
                unsafe { KillTimer(self.window, 1) };
                self.tray(NIM_DELETE);
                self.engine.borrow_mut().stop();
                unsafe { PostQuitMessage(0) };
            }
            _ => return None,
        }
        Some(0)
    }
}

unsafe extern "system" fn window_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match UI.get().and_then(|ui| ui.handle(msg, w, l)) {
        Some(r) => r,
        None => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

pub fn run(hidden: bool, read_only: bool) -> i32 {
    // SAFETY : appels Win32 classiques ; les chaînes temporaires vivent pendant chaque appel.
    unsafe {
        let dpi = GetDpiForSystem() as i32;
        let s = |v: i32| v * dpi / 96;
        let instance = GetModuleHandleW(null());
        let class = wide("BrideTemp");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.hIcon = LoadIconW(null_mut(), IDI_SHIELD);
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.hbrBackground = GetSysColorBrush(COLOR_WINDOW);
        RegisterClassW(&wc);

        // WS_CLIPCHILDREN : sans lui, le fond efface par moments les textes et les boutons.
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: s(440), bottom: s(332) };
        AdjustWindowRect(&mut r, style, 0);
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        let config = config::load();
        let title = wide(&if config.cpu_limit == config.gpu_limit {
            format!("BrideTemp - limit {:.0} °C", config.cpu_limit)
        } else {
            format!("BrideTemp - CPU {:.0} °C, GPU {:.0} °C", config.cpu_limit, config.gpu_limit)
        });
        let window = CreateWindowExW(
            WS_EX_COMPOSITED, class.as_ptr(), title.as_ptr(), style,
            (GetSystemMetrics(SM_CXSCREEN) - width) / 2, (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
            width, height, null_mut(), null_mut(), instance, null(),
        );
        if window.is_null() {
            return 1;
        }
        let font = CreateFontW(
            -s(14), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, wide("Segoe UI").as_ptr(),
        );
        let child = |class: &str, text: &str, st: u32, [x, y, w, h]: [i32; 4], id: usize| {
            let c = CreateWindowExW(
                0, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | st,
                s(x), s(y), s(w), s(h), window, id as HMENU, instance, null(),
            );
            SendMessageW(c, WM_SETFONT, font as usize, 1);
            c
        };
        let labels = [14, 66, 118, 170, 222].map(|y| child("STATIC", "", 0, [16, y, 410, 44], 0));
        let auto_start = child("BUTTON", "Start with Windows", BS_AUTOCHECKBOX as u32 | WS_TABSTOP, [16, 262, 240, 26], ID_AUTO);
        child("BUTTON", "Stop throttling", WS_TABSTOP, [266, 288, 160, 32], ID_QUIT);
        if autostart::enabled() {
            SendMessageW(auto_start, BM_SETCHECK, BST_CHECKED as usize, 0);
        }

        // Vit jusqu'à la fin du programme.
        let ui: &'static Ui = Box::leak(Box::new(Ui {
            window,
            labels,
            auto_start,
            texts: Default::default(),
            tip: RefCell::new("BrideTemp".into()),
            has_error: Cell::new(false),
            ssd_hot: Cell::new(false),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            read_only,
            engine: RefCell::new(Engine::new(config, read_only)),
        }));
        UI.set(Some(ui));
        ui.tray(NIM_ADD);
        ui.engine.borrow_mut().tick();
        ui.display();
        if !hidden {
            ui.show();
        }
        SetTimer(window, 1, 1000, None);

        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(window, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        0
    }
}
