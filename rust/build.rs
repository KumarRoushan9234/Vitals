// Gives the exe its icon using rc.exe from the Windows SDK.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=../assets/vitals.ico");
    // The window tests are kept out of the published source, so only declare them when the file is here.
    println!("cargo:rerun-if-changed=src/windows/panel");
    println!("cargo::rustc-check-cfg=cfg(window_tests)");
    if PathBuf::from("src/windows/panel/tests.rs").exists() { println!("cargo:rustc-cfg=window_tests"); }
    if env::var("CARGO_CFG_WINDOWS").is_err() { return; }
    let Some(rc) = newest_rc() else {
        println!("cargo:warning=rc.exe not found, building without an icon");
        return;
    };
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let script = out.join("app.rc");
    let icon = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../assets/vitals.ico");
    fs::write(&script, format!("1 ICON \"{}\"\n", icon.display().to_string().replace('\\', "/"))).unwrap();
    let res = out.join("app.res");
    let done = Command::new(rc).arg("/nologo").arg("/fo").arg(&res).arg(&script).status();
    assert!(done.is_ok_and(|status| status.success()), "rc.exe failed");
    println!("cargo:rustc-link-arg-bins={}", res.display());
}

fn newest_rc() -> Option<PathBuf> {
    let kits = PathBuf::from(env::var("ProgramFiles(x86)").ok()?).join("Windows Kits/10/bin");
    let mut found: Vec<PathBuf> = fs::read_dir(kits).ok()?.flatten()
        .map(|entry| entry.path().join("x64/rc.exe")).filter(|path| path.exists()).collect();
    found.sort();
    found.pop()
}
