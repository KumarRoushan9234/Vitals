//! Downloading and installing an update. Only a copy in the user's own folders replaces itself; one that a
//! package manager put there is left for it to update.
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

#[cfg(target_arch = "aarch64")]
pub const ASSET: &str = "vitals-hwbar-linux-aarch64.tar.gz";
#[cfg(not(target_arch = "aarch64"))]
pub const ASSET: &str = "vitals-hwbar-linux-x86_64.tar.gz";
const PROGRAM: &str = "vitals-hwbar";

/// Where this program was started from. Remembered, because once replaced it can no longer be asked.
pub fn program() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| std::env::current_exe().unwrap_or_default())
}

pub fn folder() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    home.join(".cache").join(PROGRAM).join(format!("update-{}", std::process::id()))
}

pub fn can_install() -> bool {
    let home = std::env::home_dir().unwrap_or_default();
    program().starts_with(home) && program().file_name().is_some_and(|name| name == PROGRAM)
}

pub fn fetch(url: &str, file: &Path) -> bool {
    let run = |command: &mut Command| command.status().map(|status| status.success());
    let curl = run(Command::new("curl").args(["-fsSL", "--proto", "=https", "--max-time", "120", "--retry", "2", "-A", "Vitals", "-o"]).arg(file).arg(url));
    // Ubuntu's desktop comes with wget and not curl.
    curl.or_else(|_| run(Command::new("wget").args(["-q", "--https-only", "--timeout=120", "-U", "Vitals", "-O"]).arg(file).arg(url))).unwrap_or(false)
}

pub fn install(archive: &Path) -> bool { replace(archive, program()) }

// Written beside the old program and then renamed over it, so it is never there half finished.
fn replace(archive: &Path, program: &Path) -> bool {
    let Some(folder) = archive.parent() else { return false };
    let unpacked = Command::new("tar").arg("-xzf").arg(archive).arg("-C").arg(folder).arg(PROGRAM).status();
    let fresh = program.with_extension("new");
    let done = unpacked.is_ok_and(|status| status.success())
        && std::fs::copy(folder.join(PROGRAM), &fresh).is_ok()
        && std::fs::set_permissions(&fresh, std::fs::Permissions::from_mode(0o755)).is_ok()
        && std::fs::rename(&fresh, program).is_ok();
    if !done { let _ = std::fs::remove_file(&fresh); }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_replaced_whole_or_not_at_all() {
        let folder = std::env::temp_dir().join(format!("vitals-replace-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(PROGRAM), "new").unwrap();
        let archive = folder.join(ASSET);
        assert!(Command::new("tar").arg("-czf").arg(&archive).arg("-C").arg(&folder).arg(PROGRAM).status().unwrap().success());
        let installed = folder.join("installed");
        std::fs::write(&installed, "old").unwrap();
        assert!(replace(&archive, &installed));
        assert_eq!(std::fs::read_to_string(&installed).unwrap(), "new");
        assert_eq!(std::fs::metadata(&installed).unwrap().permissions().mode() & 0o777, 0o755);
        std::fs::write(&archive, "not an archive").unwrap();
        assert!(!replace(&archive, &installed));
        assert_eq!(std::fs::read_to_string(&installed).unwrap(), "new");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
