//! The graphics cards. AMD's and Intel's drivers leave their figures in /sys; NVIDIA's has a library for them.
use std::ffi::{c_char, c_int, c_void, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::{Duration, Instant};

const NVIDIA: &str = "0x10de";
const IDLE_READINGS: u32 = 15; // half a minute of nothing to do
const REST: Duration = Duration::from_secs(60);

pub struct Now { pub percent: Option<i32>, pub temp: Option<i32>, pub memory_used: u64 }

struct Card { device: PathBuf, name: String, memory: u64, nvidia: bool }

pub fn text(path: impl AsRef<Path>) -> Option<String> { fs::read_to_string(path).ok().map(|t| t.trim().to_string()) }
pub fn number(path: impl AsRef<Path>) -> Option<u64> { text(path)?.parse().ok() }

/// The full paths in a folder, in order; none when there is no such folder.
pub fn entries(folder: impl AsRef<Path>) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    found.sort();
    found
}

fn cards(sys: &Path) -> Vec<Card> {
    let is_card = |p: &PathBuf| p.file_name().and_then(|n| n.to_str()?.strip_prefix("card")?.parse::<u32>().ok()).is_some();
    let mut cards: Vec<Card> = entries(sys.join("class/drm")).into_iter().filter(is_card).filter_map(|card| {
        let device = card.join("device");
        let vendor = text(device.join("vendor"))?; // virtual cards have none
        Some(Card { name: name(&device, &vendor), memory: number(device.join("mem_info_vram_total")).unwrap_or(0), nvidia: vendor == NVIDIA, device })
    }).collect();
    // The strongest first: NVIDIA's are always separate cards, and do not list their memory here.
    cards.sort_by_key(|card| std::cmp::Reverse(if card.nvidia { u64::MAX } else { card.memory }));
    cards
}

fn name(device: &Path, vendor: &str) -> String {
    let id = text(device.join("device")).unwrap_or_default();
    let known = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids"].iter()
        .find_map(|list| pci_name(&fs::read_to_string(list).ok()?, vendor, &id));
    let maker = match vendor { NVIDIA => "NVIDIA", "0x1002" => "AMD", "0x8086" => "Intel", _ => "Graphics" };
    known.map_or_else(|| format!("{maker} {id}").trim().to_string(), |name| format!("{maker} {name}"))
}

// The list has makers at the start of a line and their devices below, each after one tab.
fn pci_name(list: &str, vendor: &str, device: &str) -> Option<String> {
    let (vendor, device) = (vendor.strip_prefix("0x")?, device.strip_prefix("0x")?);
    let mut lines = list.lines().skip_while(|line| !line.starts_with(vendor)).skip(1);
    let found = lines.by_ref().take_while(|line| line.starts_with('\t') || line.starts_with('#') || line.is_empty())
        .find_map(|line| line.strip_prefix('\t')?.strip_prefix(device))?;
    // "GB206M [GeForce RTX 5060 Max-Q / Mobile]": people know the part in brackets.
    let friendly = found.split_once('[').and_then(|(_, rest)| rest.split_once(']')).map_or(found, |(inside, _)| inside);
    Some(friendly.trim().to_string())
}

/// The names to choose from, the default one first.
pub fn names() -> Vec<String> { names_in(Path::new("/sys")) }

fn names_in(sys: &Path) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for card in cards(sys) { if !names.contains(&card.name) { names.push(card.name); } }
    names
}

pub struct Gpu {
    device: PathBuf,
    nvidia: Option<Nvidia>,
    is_nvidia: bool,
    idle: u32,
    resting_until: Option<Instant>,
    pub memory_total: u64,
}

impl Gpu {
    /// The named card, or the first when it is gone or none was named.
    pub fn open(sys: &Path, wanted: Option<&str>) -> Option<Gpu> {
        let mut cards = cards(sys);
        let chosen = cards.iter().position(|card| Some(card.name.as_str()) == wanted).unwrap_or(0);
        if chosen >= cards.len() { return None; }
        let card = cards.swap_remove(chosen);
        Some(Gpu { device: card.device, nvidia: None, is_nvidia: card.nvidia, idle: 0, resting_until: None, memory_total: card.memory })
    }

    /// Never wakes a card that has gone to sleep to save power, and gives an idle one the chance to.
    pub fn read(&mut self) -> Now {
        let nothing = Now { percent: None, temp: None, memory_used: 0 };
        let power = |file: &str| text(self.device.join("power").join(file));
        let asleep = power("runtime_status").is_some_and(|state| state == "suspended" || state == "suspending");
        let resting = self.resting_until.is_some_and(|until| Instant::now() < until);
        if asleep || resting {
            self.nvidia = None; // holding on to the driver would keep the card awake
            return Now { percent: Some(0), ..nothing };
        }
        let may_sleep = power("control").is_some_and(|mode| mode == "auto");
        let now = if self.is_nvidia { self.read_nvidia() } else { self.read_files() };
        let Some(now) = now else { return nothing };
        self.idle = if now.percent == Some(0) { self.idle + 1 } else { 0 };
        self.resting_until = (may_sleep && self.idle >= IDLE_READINGS).then(|| { self.idle = 0; Instant::now() + REST });
        now
    }

    fn read_files(&self) -> Option<Now> {
        let temp = entries(self.device.join("hwmon")).iter().find_map(|chip| number(chip.join("temp1_input")));
        Some(Now {
            percent: number(self.device.join("gpu_busy_percent")).map(|p| p.min(100) as i32),
            temp: temp.map(|thousandths| (thousandths / 1000) as i32),
            memory_used: number(self.device.join("mem_info_vram_used")).unwrap_or(0),
        })
    }

    fn read_nvidia(&mut self) -> Option<Now> {
        if self.nvidia.is_none() {
            let address = fs::canonicalize(&self.device).ok()?.file_name()?.to_str()?.to_string();
            self.nvidia = Nvidia::open(&address);
        }
        let (now, total) = self.nvidia.as_ref()?.read();
        self.memory_total = total;
        Some(now)
    }
}

extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(library: *mut c_void) -> c_int;
}

/// NVIDIA's own library, borrowed only while there is something to read. It comes with the driver.
struct Nvidia {
    library: *mut c_void,
    device: *mut c_void,
    usage: unsafe extern "C" fn(*mut c_void, *mut [u32; 2]) -> c_int,
    temperature: unsafe extern "C" fn(*mut c_void, c_int, *mut u32) -> c_int,
    memory: unsafe extern "C" fn(*mut c_void, *mut [u64; 3]) -> c_int,
    shutdown: unsafe extern "C" fn() -> c_int,
}

impl Nvidia {
    fn open(address: &str) -> Option<Nvidia> {
        const LAZY: c_int = 1;
        let address = CString::new(address).ok()?;
        unsafe {
            let library = dlopen(c"libnvidia-ml.so.1".as_ptr(), LAZY);
            if library.is_null() { return None; }
            let opened = (|| {
                let find = |name: &std::ffi::CStr| { let found = dlsym(library, name.as_ptr()); (!found.is_null()).then_some(found) };
                // Every one of these is a function with exactly this shape in nvml.h.
                let start: unsafe extern "C" fn() -> c_int = std::mem::transmute(find(c"nvmlInit_v2")?);
                let shutdown: unsafe extern "C" fn() -> c_int = std::mem::transmute(find(c"nvmlShutdown")?);
                let by_address: unsafe extern "C" fn(*const c_char, *mut *mut c_void) -> c_int =
                    std::mem::transmute(find(c"nvmlDeviceGetHandleByPciBusId_v2")?);
                let usage = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *mut [u32; 2]) -> c_int>(find(c"nvmlDeviceGetUtilizationRates")?);
                let temperature = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, c_int, *mut u32) -> c_int>(find(c"nvmlDeviceGetTemperature")?);
                let memory = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *mut [u64; 3]) -> c_int>(find(c"nvmlDeviceGetMemoryInfo")?);
                if start() != 0 { return None; }
                let mut device = null_mut();
                if by_address(address.as_ptr(), &mut device) != 0 { shutdown(); return None; }
                Some(Nvidia { library, device, usage, temperature, memory, shutdown })
            })();
            if opened.is_none() { dlclose(library); }
            opened
        }
    }

    fn read(&self) -> (Now, u64) {
        let (mut usage, mut temp, mut memory) = ([0u32; 2], 0u32, [0u64; 3]); // memory: total, free, used
        unsafe {
            let percent = ((self.usage)(self.device, &mut usage) == 0).then_some(usage[0].min(100) as i32);
            let temp = ((self.temperature)(self.device, 0, &mut temp) == 0).then_some(temp as i32);
            if (self.memory)(self.device, &mut memory) != 0 { memory = [0; 3]; }
            (Now { percent, temp, memory_used: memory[2] }, memory[0])
        }
    }
}

impl Drop for Nvidia { fn drop(&mut self) { unsafe { (self.shutdown)(); dlclose(self.library); } } }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::tests::Tree;

    #[test]
    fn names_come_from_the_pci_list() {
        let list = "# comment\n1002  Advanced Micro Devices\n\t13c0  Granite Ridge [Radeon Graphics]\n\t\t1043 8877  Board\n\
                    \t744c  Navi 31 [Radeon RX 7900 XT/7900 XTX]\n10de  NVIDIA Corporation\n\t2d59  GB206M [GeForce RTX 5060 Max-Q / Mobile]\n\t0001  Plain\n";
        assert_eq!(pci_name(list, "0x1002", "0x744c").unwrap(), "Radeon RX 7900 XT/7900 XTX");
        assert_eq!(pci_name(list, "0x10de", "0x2d59").unwrap(), "GeForce RTX 5060 Max-Q / Mobile");
        assert_eq!(pci_name(list, "0x10de", "0x0001").unwrap(), "Plain");
        assert_eq!(pci_name(list, "0x1002", "0x2d59"), None, "another maker's number");
        assert_eq!(pci_name(list, "0x8086", "0x1234"), None);
    }

    #[test]
    fn reads_an_amd_card_and_lets_it_sleep() {
        let tree = Tree::new("amd", &[
            ("class/drm/card0/device/vendor", "0x1002"), ("class/drm/card0/device/device", "0xfff1"),
            ("class/drm/card0/device/mem_info_vram_total", "536870912"),
            ("class/drm/card1/device/vendor", "0x1002"), ("class/drm/card1/device/device", "0xfff2"),
            ("class/drm/card1/device/mem_info_vram_total", "8589934592"), ("class/drm/card1/device/mem_info_vram_used", "1073741824"),
            ("class/drm/card1/device/gpu_busy_percent", "37"), ("class/drm/card1/device/hwmon/hwmon3/temp1_input", "61000"),
            ("class/drm/card1/device/power/runtime_status", "active"), ("class/drm/card1/device/power/control", "auto"),
            ("class/drm/card1-HDMI-A-1/status", "connected"), ("class/drm/renderD128/device/vendor", "0x1002"),
        ]);
        assert_eq!(names_in(&tree.0), ["AMD 0xfff2", "AMD 0xfff1"], "the one with the most memory first");
        let mut gpu = Gpu::open(&tree.0, None).unwrap();
        let now = gpu.read();
        assert_eq!((now.percent, now.temp, now.memory_used, gpu.memory_total), (Some(37), Some(61), 1 << 30, 8 << 30));
        assert_eq!(Gpu::open(&tree.0, Some("AMD 0xfff1")).unwrap().memory_total, 512 << 20);

        tree.write("class/drm/card1/device/gpu_busy_percent", "0");
        for _ in 0..IDLE_READINGS { assert_eq!(gpu.read().temp, Some(61)); }
        assert_eq!((gpu.read().percent, gpu.read().temp), (Some(0), None), "left alone after half an idle minute");
        gpu.resting_until = None;
        tree.write("class/drm/card1/device/power/runtime_status", "suspended");
        tree.write("class/drm/card1/device/gpu_busy_percent", "99");
        assert_eq!((gpu.read().percent, gpu.read().temp), (Some(0), None), "a sleeping card is not asked");
        assert!(Gpu::open(&tree.0.join("nothing"), None).is_none());
    }
}
