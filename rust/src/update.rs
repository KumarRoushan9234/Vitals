//! Looks for a newer release on GitHub and installs it. Nothing here runs until the user asks.
//! `upgrade` does what differs: how to download, and how to put the new program in place.
use crate::upgrade;
use std::path::Path;
use std::sync::Mutex;

const LATEST: &str = "https://api.github.com/repos/KumarRoushan9234/Vitals/releases/latest";
const DOWNLOADS: &str = "https://github.com/KumarRoushan9234/Vitals/releases/download";
pub const PAGE: &str = "https://github.com/KumarRoushan9234/Vitals/releases/latest";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Idle,
    Checking,
    Current,
    Available(String),
    Installing,
    Ready, // the new program is in place and this one should make way
    Failed,
}

static STATE: Mutex<State> = Mutex::new(State::Idle);

pub fn state() -> State { STATE.lock().map_or(State::Idle, |state| state.clone()) }

fn set(next: State) { if let Ok(mut state) = STATE.lock() { *state = next; } }

/// Old news is dropped when the popup opens again.
pub fn forget() { if matches!(state(), State::Current | State::Failed) { set(State::Idle); } }

/// The user clicked the row: look for a newer release, or install the one already found. `changed` is called
/// from another thread when the answer is in. Returns true when this copy cannot replace itself, so the
/// download page should be opened instead.
pub fn clicked(changed: impl Fn() + Send + 'static) -> bool {
    let next: Box<dyn FnOnce() -> State + Send> = match state() {
        State::Checking | State::Installing | State::Ready => return false,
        State::Available(_) if !upgrade::can_install() => return true,
        State::Available(version) => {
            set(State::Installing);
            Box::new(move || if install(&version, &upgrade::folder(), upgrade::fetch, upgrade::install) { State::Ready } else { State::Failed })
        }
        _ => {
            set(State::Checking);
            Box::new(|| check(VERSION, &upgrade::folder(), upgrade::fetch))
        }
    };
    std::thread::spawn(move || { set(next()); changed(); });
    false
}

type Fetch = fn(&str, &Path) -> bool;

fn check(current: &str, folder: &Path, fetch: Fetch) -> State {
    let file = folder.join("latest.json");
    let found = (|| {
        std::fs::create_dir_all(folder).ok()?;
        if !fetch(LATEST, &file) { return None; }
        tag(&std::fs::read_to_string(&file).ok()?)
    })();
    let _ = std::fs::remove_dir_all(folder);
    match found {
        Some(latest) if parts(&latest) > parts(current) => State::Available(latest),
        Some(_) => State::Current,
        None => State::Failed,
    }
}

// Downloads the release's file, and runs it only if it matches the fingerprint published beside it.
fn install(version: &str, folder: &Path, fetch: Fetch, apply: fn(&Path) -> bool) -> bool {
    let done = (|| {
        let _ = std::fs::remove_dir_all(folder);
        std::fs::create_dir_all(folder).ok()?;
        let (file, sums) = (folder.join(upgrade::ASSET), folder.join("SHA256SUMS"));
        let release = format!("{DOWNLOADS}/v{version}");
        if !fetch(&format!("{release}/{}", upgrade::ASSET), &file) || !fetch(&format!("{release}/SHA256SUMS"), &sums) { return None; }
        let wanted = listed(&std::fs::read_to_string(&sums).ok()?, upgrade::ASSET)?;
        (sha256(&std::fs::read(&file).ok()?) == wanted && apply(&file)).then_some(())
    })();
    let _ = std::fs::remove_dir_all(folder);
    done.is_some()
}

// "1.2.3" as numbers; None for anything else, so nothing odd ever reaches a web address.
fn parts(version: &str) -> Option<[u32; 3]> {
    let mut numbers = version.split('.').map(|n| n.bytes().all(|b| b.is_ascii_digit()).then(|| n.parse().ok()).flatten());
    let found = [numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some(found)
}

// The version in GitHub's description of a release.
fn tag(json: &str) -> Option<String> {
    let value = json.split_once("\"tag_name\"")?.1.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let version = value.split_once('"')?.0;
    let version = version.strip_prefix('v').unwrap_or(version);
    parts(version).map(|_| version.to_string())
}

fn listed(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim_start().trim_start_matches('*') == name && hash.len() == 64).then(|| hash.to_ascii_lowercase())
    })
}

// Written out here because Windows has no crates to lean on. FIPS 180-4.
fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 { message.push(0); }
    message.extend((data.len() as u64 * 8).to_be_bytes());
    for block in message.chunks(64) {
        let mut w = [0u32; 64];
        for (i, word) in block.chunks(4).enumerate() { w[i] = word.iter().fold(0, |all, &b| all << 8 | b as u32); }
        for i in 16..64 {
            let small = |x: u32, a, b, c| x.rotate_right(a) ^ x.rotate_right(b) ^ (x >> c);
            w[i] = w[i - 16].wrapping_add(small(w[i - 15], 7, 18, 3)).wrapping_add(w[i - 7]).wrapping_add(small(w[i - 2], 17, 19, 10));
        }
        let mut v = h;
        for i in 0..64 {
            let [a, b, c, d, e, f, g, last] = v;
            let big = |x: u32, p, q, r| x.rotate_right(p) ^ x.rotate_right(q) ^ x.rotate_right(r);
            let first = last.wrapping_add(big(e, 6, 11, 25)).wrapping_add((e & f) ^ (!e & g)).wrapping_add(K[i]).wrapping_add(w[i]);
            let second = big(a, 2, 13, 22).wrapping_add((a & b) ^ (a & c) ^ (b & c));
            v = [first.wrapping_add(second), a, b, c, d.wrapping_add(first), e, f, g];
        }
        for (total, part) in h.iter_mut().zip(v) { *total = total.wrapping_add(part); }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprints_match_the_standard() {
        assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
        assert_eq!(sha256(&[b'a'; 1_000_000]), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    #[test]
    #[ignore = "asks the real GitHub: cargo test live_check -- --ignored"]
    fn live_check() {
        let state = check(VERSION, &folder("live"), upgrade::fetch);
        println!("{state:?}");
        assert!(matches!(state, State::Current | State::Available(_)));
    }

    #[test]
    fn releases_are_read_carefully() {
        assert_eq!(tag(r#"{"url":"x","tag_name": "v2.1.0","name":"n"}"#).as_deref(), Some("2.1.0"));
        for bad in [r#"{"tag_name":"../../evil"}"#, r#"{"tag_name":"v2.1"}"#, r#"{"tag_name":"v2.1.0-beta"}"#, r#"{"message":"rate limit"}"#, ""] {
            assert_eq!(tag(bad), None, "{bad}");
        }
        assert!(parts("2.10.0") > parts("2.9.9") && parts("3.0.0") > parts("2.9.9") && parts("+1.0.0").is_none());
        let sums = format!("{}  other\n{} *Setup.exe\nshort  Setup.exe\n", "a".repeat(64), "B".repeat(64));
        assert_eq!(listed(&sums, "Setup.exe"), Some("b".repeat(64)));
        assert_eq!(listed(&sums, "missing"), None);
    }

    fn folder(name: &str) -> std::path::PathBuf { std::env::temp_dir().join(format!("vitals-update-{name}-{}", std::process::id())) }

    // A pretend GitHub: what it hands out depends only on the end of the address.
    fn github(url: &str, file: &Path) -> bool {
        let content = if url == LATEST { r#"{"tag_name":"v9.0.0"}"#.to_string() }
            else if url.ends_with("SHA256SUMS") { format!("{}  {}\n", sha256(b"new program"), upgrade::ASSET) }
            else { "new program".into() };
        std::fs::write(file, content).is_ok()
    }

    #[test]
    fn a_newer_release_is_found_and_only_a_matching_download_is_installed() {
        assert_eq!(check("2.0.0", &folder("a"), github), State::Available("9.0.0".into()));
        assert_eq!(check("9.0.0", &folder("b"), github), State::Current);
        assert_eq!(check("2.0.0", &folder("c"), |_, _| false), State::Failed, "offline");
        assert!(install("9.0.0", &folder("d"), github, |file| std::fs::read(file).unwrap() == b"new program"));
        let tampered: Fetch = |url, file| github(url, file) && (url.ends_with("SHA256SUMS") || std::fs::write(file, "something else").is_ok());
        assert!(!install("9.0.0", &folder("e"), tampered, |_| panic!("must never run")));
        assert!(!install("9.0.0", &folder("f"), |_, _| false, |_| panic!("must never run")));
        assert!(!folder("d").exists() && !folder("e").exists(), "nothing is left behind");
    }
}
