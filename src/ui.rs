//! Fenêtre Win32 et icône près de l'horloge. Tout tourne sur un seul thread.
use crate::{autostart, config::{self, Config}, engine::Engine, graph, lang::{self, tr}};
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
const ID_LANG: usize = 4;
const ID_HELP: usize = 5;
const ID_LIMIT: usize = 6;
const SS_OWNERDRAW: u32 = 0xD; // idem
const SS_NOPREFIX: u32 = 0x80; // absente de windows-sys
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
    names: [HWND; 4], // matériel, sous les quatre premiers
    auto_start: HWND,
    quit: HWND,
    help: HWND,
    limits: [HWND; 2], // listes de choix : CPU, GPU
    language: HWND,
    graph: HWND,
    font: HFONT,
    dpi: i32,
    texts: RefCell<[String; 5]>,
    name_texts: RefCell<[String; 4]>,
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

/// L'icône du programme (ressource n° 1), à la taille demandée ; le bouclier de Windows en secours.
fn icon(size: SYSTEM_METRICS_INDEX) -> HICON {
    unsafe {
        let px = GetSystemMetrics(size);
        let h = LoadImageW(GetModuleHandleW(null()), 1 as _, IMAGE_ICON, px, px, LR_SHARED);
        if h.is_null() { LoadIconW(null_mut(), IDI_SHIELD) } else { h }
    }
}

fn temp(t: Option<f64>) -> String {
    t.map_or("--".into(), |t| format!("{t:.0} °C"))
}

fn title(c: &Config) -> String {
    if c.cpu_limit == c.gpu_limit {
        format!("BrideTemp - {} {:.0} °C", tr("limit", "limite"), c.cpu_limit)
    } else {
        format!("BrideTemp - CPU {:.0} °C, GPU {:.0} °C", c.cpu_limit, c.gpu_limit)
    }
}

/// Explication courte, avec les limites en cours.
fn how_it_works(c: &Config) -> String {
    let (cpu, gpu) = (c.cpu_limit, c.gpu_limit);
    let game = if c.game_mode {
        tr("GAMES\nWhen a game is in full screen, CPU turbo is allowed while the PC is cool enough. BrideTemp never touches the game itself.",
            "JEUX\nQuand un jeu est en plein écran, le turbo du processeur est permis tant que le PC est assez frais. BrideTemp ne touche jamais au jeu.")
    } else {
        tr("GAMES\nGame mode is turned off in your settings.", "JEUX\nLe mode jeu est désactivé dans tes réglages.")
    };
    if lang::french() {
        format!("CHAQUE SECONDE\nBrideTemp lit la température du processeur (CPU) et de la carte graphique NVIDIA (GPU).\n\n\
            SI ÇA CHAUFFE\nIl baisse leur fréquence par petits pas, pour rester sous {cpu:.0} °C (CPU) et {gpu:.0} °C (GPU). \
            Un pic d'une ou deux secondes reste possible. \
            Choisis tes limites dans les deux listes « Max ».\n\n\
            QUAND ÇA REFROIDIT\nIl rend la vitesse petit à petit.\n\n{game}\n\n\
            QUAND TU ARRÊTES\nTes réglages d'origine reviennent.\n\n\
            Un PC plus frais peut aussi être plus lent.")
    } else {
        format!("EVERY SECOND\nBrideTemp reads the temperature of the processor (CPU) and the NVIDIA graphics card (GPU).\n\n\
            WHEN IT GETS HOT\nIt lowers their clocks in small steps, to stay under {cpu:.0} °C (CPU) and {gpu:.0} °C (GPU). \
            A spike of a second or two is still possible. \
            Choose your limits in the two \"Max\" lists.\n\n\
            WHEN IT COOLS DOWN\nIt gives the speed back little by little.\n\n{game}\n\n\
            WHEN YOU STOP IT\nYour original settings come back.\n\n\
            A cooler PC can also be a slower one.")
    }
}

impl Ui {
    /// Textes fixes ; les autres sont refaits à chaque affichage.
    fn translate(&self) {
        let title = title(&self.engine.borrow().config);
        for (h, text) in [
            (self.window, title.as_str()),
            (self.auto_start, tr("Start with Windows", "Démarrer avec Windows")),
            (self.quit, tr("Stop throttling", "Arrêter le bridage")),
            (self.help, tr("How it works", "Comment ça marche")),
            (self.language, tr("FR", "EN")), // la langue proposée
        ] {
            unsafe { SetWindowTextW(h, wide(text).as_ptr()) };
        }
    }

    fn tray(&self, action: NOTIFY_ICON_MESSAGE) {
        // SAFETY : structure d'entiers et de handles, zéro est valide ; szTip reste terminé par zéro.
        unsafe {
            let mut n: NOTIFYICONDATAW = zeroed();
            n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            n.hWnd = self.window;
            n.uID = 1;
            n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            n.uCallbackMessage = WM_TRAY;
            n.hIcon = icon(SM_CXSMICON);
            for (dst, src) in n.szTip.iter_mut().take(127).zip(self.tip.borrow().encode_utf16()) {
                *dst = src;
            }
            Shell_NotifyIconW(action, &n);
        }
    }

    fn display(&self) {
        // Les textes sont préparés d'abord : SetWindowText rappelle window_proc,
        // aucun emprunt du moteur ne doit rester ouvert à ce moment-là.
        let (texts, names, tip) = {
            let e = self.engine.borrow();
            self.has_error.set(!e.error.is_empty());
            let state = if !e.error.is_empty() {
                e.error.clone()
            } else if self.read_only {
                tr("Read-only: nothing is throttled.", "Lecture seule : rien n'est bridé.").into()
            } else if e.gaming() {
                tr("Game mode active: turbo allowed while the PC stays cool.", "Mode jeu actif : turbo permis tant que le PC reste frais.").into()
            } else {
                tr("Throttling active. Closing this window keeps it running near the clock.",
                    "Bridage actif. Fermer la fenêtre la réduit près de l'horloge.").into()
            };
            // Pas de notification : la ligne passe simplement en rouge près du seuil du constructeur.
            self.ssd_hot.set(e.ssd.is_some_and(|s| s.temp >= s.warning - 3.0));
            let (peak, allowed) = (tr("peak", "pic"), tr("Allowed frequency:", "Fréquence autorisée :"));
            let colon = tr(":", " :"); // le français met une espace avant
            let texts = [
                format!("CPU{colon} {}   ({peak} {:.0} °C){}\n{allowed} {} MHz", temp(e.cpu_temp), e.cpu_peak,
                    e.cpu_watts.map_or(String::new(), |w| format!("   {w:.0} W")), e.cpu.level),
                if e.gpu_present {
                    format!("GPU{colon} {}   ({peak} {:.0} °C)\n{allowed} {} MHz", temp(e.gpu_temp), e.gpu_peak, e.gpu.level)
                } else {
                    tr("GPU: no NVIDIA card\nOnly the CPU is throttled", "GPU : aucune carte NVIDIA\nSeul le processeur est bridé").into()
                },
                e.ssd.map_or(tr("SSD: temperature unavailable", "SSD : température non disponible").into(), |s| {
                    format!("SSD{colon} {:.0} °C   ({peak} {:.0} °C)\n{} {:.0} °C", s.temp, e.ssd_peak,
                        tr("Manufacturer warning:", "Alerte constructeur :"), s.warning)
                }),
                format!("RAM{colon} {}\n{} {}",
                    e.memory.map_or("--".into(), |(used, total)| {
                        if lang::french() {
                            format!("{used:.1} / {total:.0} Go utilisés").replace('.', ",")
                        } else {
                            format!("{used:.1} / {total:.0} GB used")
                        }
                    }),
                    tr("Battery:", "Batterie :"),
                    e.battery.as_deref().unwrap_or("--")),
                state,
            ];
            (texts, e.names(), format!("BrideTemp - CPU {}, GPU {}, SSD {}", temp(e.cpu_temp), temp(e.gpu_temp), temp(e.ssd.map(|s| s.temp))))
        };
        if self.visible() {
            unsafe { InvalidateRect(self.graph, null(), 0) };
            let old = self.texts.replace(texts.clone());
            for i in 0..texts.len() {
                if old[i] != texts[i] {
                    unsafe { SetWindowTextW(self.labels[i], wide(&texts[i]).as_ptr()) };
                }
            }
            let old = self.name_texts.replace(names.clone());
            for i in 0..names.len() {
                if old[i] != names[i] {
                    unsafe { SetWindowTextW(self.names[i], wide(&names[i]).as_ptr()) };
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

    /// Limite choisie dans les listes : appliquée tout de suite, puis enregistrée.
    fn change_limits(&self) {
        let [cpu, gpu] = self.limits.map(|h| (config::MIN + unsafe { SendMessageW(h, CB_GETCURSEL, 0, 0) } as i32) as f64);
        self.engine.borrow_mut().set_limits(cpu, gpu);
        self.translate(); // le titre affiche les limites
        if !config::save_limits(cpu, gpu) {
            message(self.window, tr("The limits work for now, but could not be saved.", "Les limites sont appliquées, mais n'ont pas pu être enregistrées."));
        }
    }

    fn toggle_autostart(&self) {
        let on = unsafe { SendMessageW(self.auto_start, BM_GETCHECK, 0, 0) } == BST_CHECKED as isize;
        if !autostart::set(on) {
            let previous = if on { BST_UNCHECKED } else { BST_CHECKED };
            unsafe { SendMessageW(self.auto_start, BM_SETCHECK, previous as usize, 0) };
            message(self.window, tr("Unable to modify auto-start.", "Impossible de modifier le démarrage automatique."));
        }
    }

    fn menu(&self) {
        unsafe {
            let mut p: POINT = zeroed();
            GetCursorPos(&mut p);
            let menu = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING, ID_SHOW, wide(tr("Show", "Afficher")).as_ptr());
            AppendMenuW(menu, MF_STRING, ID_QUIT, wide(tr("Stop throttling and quit", "Arrêter le bridage et quitter")).as_ptr());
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
            WM_DRAWITEM => {
                // SAFETY : pour ce message, Windows transmet toujours une DRAWITEMSTRUCT valide.
                let d = unsafe { &*(l as *const DRAWITEMSTRUCT) };
                if let (true, Ok(e)) = (d.hwndItem == self.graph, self.engine.try_borrow()) {
                    graph::draw(d, &e, self.font, |v| v * self.dpi / 96);
                }
                return Some(1);
            }
            WM_CTLCOLORSTATIC => unsafe {
                SetBkMode(w as HDC, TRANSPARENT as _);
                // Couleurs au format 0xBBVVRR : rouge brique ou vert foncé.
                let state = l as HWND == self.labels[4];
                if state && self.has_error.get() || l as HWND == self.labels[2] && self.ssd_hot.get() {
                    SetTextColor(w as HDC, 0x2222B2);
                } else if state {
                    SetTextColor(w as HDC, 0x006400);
                } else if self.names.contains(&(l as HWND)) {
                    SetTextColor(w as HDC, 0x707070);
                }
                return Some(GetSysColorBrush(COLOR_WINDOW) as LRESULT);
            },
            WM_COMMAND => match w & 0xFFFF {
                ID_AUTO => self.toggle_autostart(),
                ID_QUIT => unsafe {
                    DestroyWindow(self.window);
                },
                ID_SHOW => self.show(),
                ID_LIMIT if (w >> 16) as u32 == CBN_SELCHANGE => self.change_limits(),
                ID_HELP => {
                    // Le texte est prêt avant la boîte : la mesure continue pendant qu'elle est ouverte.
                    let text = how_it_works(&self.engine.borrow().config);
                    message(self.window, &text);
                }
                ID_LANG => {
                    lang::toggle();
                    self.engine.borrow_mut().refresh_details(); // texte de la batterie
                    self.translate();
                    self.display();
                }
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
        wc.hIcon = icon(SM_CXICON);
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.hbrBackground = GetSysColorBrush(COLOR_WINDOW);
        RegisterClassW(&wc);

        // WS_CLIPCHILDREN : sans lui, le fond efface par moments les textes et les boutons.
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: s(440), bottom: s(530) };
        AdjustWindowRect(&mut r, style, 0);
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        let config = config::load();
        let title = wide(&title(&config));
        let window = CreateWindowExW(
            WS_EX_COMPOSITED, class.as_ptr(), title.as_ptr(), style,
            (GetSystemMetrics(SM_CXSCREEN) - width) / 2, (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
            width, height, null_mut(), null_mut(), instance, null(),
        );
        if window.is_null() {
            return 1;
        }
        SendMessageW(window, WM_SETICON, ICON_SMALL as usize, icon(SM_CXSMICON) as isize);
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
        let labels = [14, 84, 154, 224, 424].map(|y| child("STATIC", "", 0, [16, y, if y < 150 { 300 } else { 410 }, 40], 0));
        // SS_NOPREFIX : un « & » dans un nom reste un « & ».
        let names = [54, 124, 194, 264].map(|y| child("STATIC", "", SS_NOPREFIX, [16, y, if y < 190 { 300 } else { 410 }, 20], 0));
        let limits = [(44, config.cpu_limit), (102, config.gpu_limit)].map(|(y, limit)| {
            // La hauteur compte la liste ouverte.
            let list = child("COMBOBOX", "", CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP, [320, y, 106, 260], ID_LIMIT);
            for t in config::MIN..=config::MAX {
                SendMessageW(list, CB_ADDSTRING, 0, wide(&format!("Max {t} °C")).as_ptr() as LPARAM);
            }
            SendMessageW(list, CB_SETCURSEL, (limit.round() as i32 - config::MIN) as usize, 0);
            list
        });
        let graph = child("STATIC", "", SS_OWNERDRAW, [16, 294, 410, 122], 0);
        let small = CreateFontW(
            -s(12), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, wide("Segoe UI").as_ptr(),
        );
        let auto_start = child("BUTTON", "", BS_AUTOCHECKBOX as u32 | WS_TABSTOP, [16, 460, 240, 26], ID_AUTO);
        let quit = child("BUTTON", "", WS_TABSTOP, [266, 486, 160, 32], ID_QUIT);
        let help = child("BUTTON", "", WS_TABSTOP, [16, 486, 160, 32], ID_HELP);
        let language = child("BUTTON", "", WS_TABSTOP, [386, 10, 40, 26], ID_LANG);
        if autostart::enabled() {
            SendMessageW(auto_start, BM_SETCHECK, BST_CHECKED as usize, 0);
        }

        // Vit jusqu'à la fin du programme.
        let ui: &'static Ui = Box::leak(Box::new(Ui {
            window,
            labels,
            names,
            auto_start,
            quit,
            help,
            limits,
            language,
            graph,
            font: small,
            dpi,
            texts: Default::default(),
            name_texts: Default::default(),
            tip: RefCell::new("BrideTemp".into()),
            has_error: Cell::new(false),
            ssd_hot: Cell::new(false),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            read_only,
            engine: RefCell::new(Engine::new(config, read_only)),
        }));
        UI.set(Some(ui));
        ui.translate();
        if !ui.engine.borrow().gpu_present {
            ShowWindow(limits[1], SW_HIDE);
        }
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
