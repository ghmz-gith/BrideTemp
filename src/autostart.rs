//! Démarrage avec Windows, par une tâche planifiée avec droits administrateur.
use std::{env, fs, os::windows::process::CommandExt, path::PathBuf, process::Command};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn schtasks(args: &[&str]) -> bool {
    let root = env::var_os("SystemRoot").map(PathBuf::from).unwrap_or("C:\\Windows".into());
    Command::new(root.join("System32\\schtasks.exe"))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
}

pub fn enabled() -> bool {
    schtasks(&["/query", "/tn", "BrideTemp"])
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn set(on: bool) -> bool {
    if !on {
        return schtasks(&["/delete", "/f", "/tn", "BrideTemp"]);
    }
    let (Ok(domain), Ok(user), Ok(exe)) = (env::var("USERDOMAIN"), env::var("USERNAME"), env::current_exe()) else {
        return false;
    };
    let user = escape(&format!("{domain}\\{user}"));
    let exe = escape(&exe.to_string_lossy());
    // XML nécessaire : par défaut schtasks ne démarre pas sur batterie et coupe après 72 h.
    let xml = [
        r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">"#,
        &format!("<Triggers><LogonTrigger><UserId>{user}</UserId></LogonTrigger></Triggers>"),
        &format!(r#"<Principals><Principal id="A"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>"#),
        "<Settings><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit></Settings>",
        &format!(r#"<Actions Context="A"><Exec><Command>{exe}</Command><Arguments>--reduit</Arguments></Exec></Actions></Task>"#),
    ]
    .concat();
    let bytes: Vec<u8> = "\u{feff}".encode_utf16().chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    let file = env::temp_dir().join(format!("BrideTemp-{}.xml", std::process::id()));
    let ok = fs::write(&file, bytes).is_ok()
        && schtasks(&["/create", "/f", "/tn", "BrideTemp", "/xml", &file.to_string_lossy()]);
    let _ = fs::remove_file(file);
    ok
}
