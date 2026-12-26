//! Downloading and installing an update, with the curl that comes with Windows and our own installer.
use crate::win::*;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const ASSET: &str = "VitalsRustSetup.exe";
const NO_WINDOW: u32 = 0x0800_0000;

// One fixed name: the installer closes us mid-update, so the next check is what clears it away.
pub fn folder() -> PathBuf { std::env::temp_dir().join("vitals-update") }

// The installer replaces the installed copy, so only that one can update itself this way.
pub fn can_install() -> bool {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else { return false };
    let installed = PathBuf::from(local).join(r"Programs\Vitals\Vitals.exe");
    std::env::current_exe().is_ok_and(|exe| exe.as_os_str().eq_ignore_ascii_case(installed.as_os_str()))
}

pub fn fetch(url: &str, file: &Path) -> bool {
    // By its full path, so another curl.exe cannot stand in.
    let mut system = [0u16; 260];
    unsafe { GetSystemDirectoryW(system.as_mut_ptr(), 260); }
    Command::new(format!(r"{}\curl.exe", narrow(&system)))
        .args(["-fsSL", "--proto", "=https", "--max-time", "120", "--retry", "2", "-A", "Vitals", "-o"]).arg(file).arg(url)
        .creation_flags(NO_WINDOW).status().is_ok_and(|status| status.success())
}

// The installer closes this program, replaces it and starts the new one.
pub fn install(setup: &Path) -> bool {
    Command::new(setup).args(["/silent", "/start"]).status().is_ok_and(|status| status.success())
}
