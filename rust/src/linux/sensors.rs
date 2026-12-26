//! Readings, per-app usage and what this PC is, from the files Linux keeps in /proc and /sys.
use crate::gpu::{self, entries, number, text, Gpu};
use crate::logic::Usage;
use crate::reading::{Metric, Metrics, Reading};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

const PAGE: i64 = 4096;
const TICKS: f64 = 100.0; // clock ticks per second in /proc, the same on every Linux
const SECTOR: u64 = 512; // the unit of diskstats, whatever the disk really uses
const TERMINATE: i32 = 15; // asks politely, so an app can still save

extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
    fn geteuid() -> u32;
}

/// How far some totals have moved since the last look, per second.
#[derive(Default)]
struct Rate { last: Option<(Instant, [u64; 2])> }

impl Rate {
    fn per_second(&mut self, totals: [u64; 2]) -> Option<[f64; 2]> {
        let now = Instant::now();
        let (then, last) = self.last.replace((now, totals))?;
        let seconds = (now - then).as_secs_f64();
        // A total only shrinks when a device comes or goes; count that moment as nothing.
        (seconds > 0.0).then(|| [0, 1].map(|i| totals[i].saturating_sub(last[i]) as f64 / seconds))
    }
}

pub struct Sensors {
    proc: PathBuf,
    sys: PathBuf,
    last_cpu: Option<(u64, u64)>, // idle and total
    gpu: Option<Gpu>,
    gpu_name: Option<String>, // the card `gpu` was opened for
    network: Rate,
    disk: Rate,
    energy: Rate,
}

impl Sensors {
    pub fn new() -> Sensors { Sensors::at("/proc".into(), "/sys".into()) }

    fn at(proc: PathBuf, sys: PathBuf) -> Sensors {
        Sensors { proc, sys, last_cpu: None, gpu: None, gpu_name: None, network: Rate::default(), disk: Rate::default(), energy: Rate::default() }
    }

    /// Reads what is wanted and lets go of what is not. Rates are None until there is an earlier read to compare with.
    pub fn read(&mut self, wanted: Metrics, gpu: Option<&str>) -> Reading {
        let mut reading = Reading { cpu_percent: self.cpu_percent(), cpu_ghz: self.cpu_ghz(), ..Reading::default() };
        if let Some((total, available)) = memory(&self.proc) {
            let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
            let used = total.saturating_sub(available);
            reading.ram_percent = Some((100.0 * used as f64 / total as f64).round() as i32);
            (reading.ram_used_gb, reading.ram_total_gb) = (Some(gb(used)), Some(gb(total)));
        }
        if wanted.has(Metric::Gpu) { self.read_gpu(&mut reading, gpu); } else { self.gpu = None; }
        if wanted.has(Metric::System) {
            reading.system_temp = processor_temp(&self.sys);
            let energy = number(self.sys.join("class/powercap/intel-rapl:0/energy_uj")); // most systems keep this to root
            reading.cpu_watts = energy.and_then(|e| self.energy.per_second([e, 0])).map(|[microjoules, _]| microjoules / 1e6);
        } else { self.energy = Rate::default(); }
        if wanted.has(Metric::Network) {
            let rate = self.network_totals().and_then(|totals| self.network.per_second(totals));
            (reading.net_down, reading.net_up) = rate.map(|[down, up]| (down, up)).unzip();
        } else { self.network = Rate::default(); }
        if wanted.has(Metric::Disk) {
            let rate = self.disk_totals().and_then(|totals| self.disk.per_second(totals));
            reading.disk_percent = rate.map(|[busy_ms, _]| (busy_ms / 10.0).round().min(100.0) as i32);
            reading.disk_rate = rate.map(|[_, bytes]| bytes);
        } else { self.disk = Rate::default(); }
        if wanted.has(Metric::Battery) {
            if let Some((percent, plugged)) = battery(&self.sys) { (reading.battery_percent, reading.charging) = (Some(percent), plugged); }
        }
        reading
    }

    fn cpu_percent(&mut self) -> Option<i32> {
        let stat = text(self.proc.join("stat"))?;
        let times: Vec<u64> = stat.lines().next()?.split_whitespace().skip(1).take(8).filter_map(|t| t.parse().ok()).collect();
        let (idle, total) = (times.get(3)? + times.get(4).unwrap_or(&0), times.iter().sum::<u64>()); // idle, and waiting for a disk
        let (last_idle, last_total) = self.last_cpu.replace((idle, total))?;
        let elapsed = total.saturating_sub(last_total);
        if elapsed == 0 { return None; }
        let busy = elapsed.saturating_sub(idle.saturating_sub(last_idle));
        Some((100.0 * busy as f64 / elapsed as f64).round() as i32)
    }

    // The average over all cores.
    fn cpu_ghz(&self) -> Option<f64> {
        let mut cores: Vec<f64> = entries(self.sys.join("devices/system/cpu/cpufreq")).iter()
            .filter_map(|policy| number(policy.join("scaling_cur_freq"))).map(|khz| khz as f64 / 1e6).collect();
        if cores.is_empty() {
            let info = text(self.proc.join("cpuinfo"))?;
            cores = info.lines().filter(|l| l.starts_with("cpu MHz")).filter_map(|l| l.split(':').nth(1)?.trim().parse::<f64>().ok())
                .map(|mhz| mhz / 1000.0).collect();
        }
        (!cores.is_empty()).then(|| cores.iter().sum::<f64>() / cores.len() as f64)
    }

    fn read_gpu(&mut self, reading: &mut Reading, wanted: Option<&str>) {
        if self.gpu.is_none() || self.gpu_name.as_deref() != wanted {
            self.gpu = Gpu::open(&self.sys, wanted);
            self.gpu_name = wanted.map(str::to_string);
        }
        let Some(gpu) = &mut self.gpu else { return };
        let now = gpu.read();
        (reading.gpu_percent, reading.gpu_temp) = (now.percent, now.temp);
        if now.temp.is_some() && gpu.memory_total > 0 {
            reading.gpu_memory_used_mb = Some(now.memory_used >> 20);
            reading.gpu_memory_total_mb = Some(gpu.memory_total >> 20);
        }
    }

    // Real adapters only: a VPN or a container bridge would count the same bytes again.
    fn network_totals(&self) -> Option<[u64; 2]> {
        let table = text(self.proc.join("net/dev"))?;
        let mut totals = [0, 0];
        for line in table.lines() {
            let Some((name, numbers)) = line.split_once(':') else { continue };
            if !self.sys.join("class/net").join(name.trim()).join("device").exists() { continue; }
            let numbers: Vec<u64> = numbers.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            totals[0] += numbers.first().unwrap_or(&0);
            totals[1] += numbers.get(8).unwrap_or(&0);
        }
        Some(totals)
    }

    // Milliseconds the busiest disk has been busy, and the bytes moved by all of them.
    fn disk_totals(&self) -> Option<[u64; 2]> {
        let table = text(self.proc.join("diskstats"))?;
        let mut totals = [0u64, 0];
        for line in table.lines() {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let at = |i: usize| fields.get(i).and_then(|f| f.parse::<u64>().ok()).unwrap_or(0);
            // Whole physical disks: partitions are not listed here, and virtual ones have no device.
            if fields.len() < 13 || !self.sys.join("block").join(fields[2]).join("device").exists() { continue; }
            totals[0] = totals[0].max(at(12));
            totals[1] += (at(5) + at(9)) * SECTOR;
        }
        Some(totals)
    }
}

impl Default for Sensors { fn default() -> Sensors { Sensors::new() } }

// Total and available bytes.
fn memory(proc: &Path) -> Option<(u64, u64)> {
    let info = text(proc.join("meminfo"))?;
    let find = |name: &str| {
        let line = info.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?;
        Some(line.split_whitespace().next()?.parse::<u64>().ok()? * 1024)
    };
    Some((find("MemTotal").filter(|&total| total > 0)?, find("MemAvailable")?))
}

// The processor's own sensor: the whole package where there is one, or the hottest core.
fn processor_temp(sys: &Path) -> Option<i32> {
    let degrees = |thousandths: u64| (thousandths / 1000) as i32;
    for chip in entries(sys.join("class/hwmon")) {
        let name = text(chip.join("name")).unwrap_or_default();
        if !["coretemp", "k10temp", "zenpower", "cpu_thermal"].contains(&name.as_str()) { continue; }
        let sensors: Vec<(String, u64)> = (1..=64).filter_map(|i| {
            Some((text(chip.join(format!("temp{i}_label"))).unwrap_or_default(), number(chip.join(format!("temp{i}_input")))?))
        }).collect();
        let package = sensors.iter().find(|(label, _)| label.starts_with("Package") || label == "Tctl" || label == "Tdie");
        if let Some(found) = package.map(|s| s.1).or(sensors.iter().map(|s| s.1).max()) { return Some(degrees(found)); }
    }
    entries(sys.join("class/thermal")).iter()
        .find(|zone| text(zone.join("type")).is_some_and(|kind| kind == "x86_pkg_temp" || kind.starts_with("cpu")))
        .and_then(|zone| number(zone.join("temp"))).map(degrees)
}

fn battery(sys: &Path) -> Option<(i32, bool)> {
    let battery = entries(sys.join("class/power_supply")).into_iter().find(|supply| {
        // A wireless mouse has a battery too, but it does not power the computer.
        text(supply.join("type")).is_some_and(|t| t == "Battery") && text(supply.join("scope")).is_none_or(|s| s != "Device")
    })?;
    let percent = number(battery.join("capacity"))?.min(100) as i32;
    Some((percent, text(battery.join("status")).is_some_and(|status| status != "Discharging")))
}

/// What this PC can show at all. Asked when the popup opens.
pub fn available() -> Metrics {
    let sys = Path::new("/sys");
    Metrics::of(&Metric::ALL.into_iter().filter(|metric| match metric {
        Metric::System => processor_temp(sys).is_some(),
        Metric::Battery => battery(sys).is_some(),
        Metric::Gpu => !gpu::names().is_empty(),
        _ => true,
    }).collect::<Vec<_>>())
}

/// Samples every process. Lives only while the popup is open.
pub struct Processes {
    clock: Option<Instant>,
    last: HashMap<(u32, u64), (u64, u64)>, // by number and start time, which guards against reuse: ticks, and nanoseconds of GPU
    cores: f64,
}

struct Process { name: String, started: u64, ticks: u64, memory: i64 }

fn process(folder: &Path) -> Option<Process> {
    let stat = text(folder.join("stat"))?;
    // The name is in brackets and may itself contain anything, brackets and spaces included.
    let (start, end) = (stat.find('(')?, stat.rfind(')')?);
    let fields: Vec<&str> = stat[end + 1..].split_whitespace().collect();
    let field = |i: usize| fields.get(i).and_then(|f| f.parse::<u64>().ok());
    let pages: Vec<i64> = text(folder.join("statm"))?.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    let memory = (pages.get(1)? - pages.get(2)?).max(0) * PAGE; // without what is shared with others
    // The kernel cuts names at 15 letters; the program file has the whole one, when we may look.
    let program = fs::read_link(folder.join("exe")).ok().and_then(|exe| Some(exe.file_name()?.to_str()?.trim_end_matches(" (deleted)").to_string()));
    let name = program.unwrap_or_else(|| stat[start + 1..end].to_string());
    Some(Process { name, started: field(19)?, ticks: field(11)? + field(12)?, memory })
}

// Nanoseconds an app has kept the graphics card busy, from what the driver writes next to each open card.
fn gpu_time(folder: &Path) -> u64 {
    let mut seen = HashSet::new();
    let mut engines: HashMap<String, u64> = HashMap::new();
    for file in entries(folder.join("fd")) {
        if !fs::read_link(&file).is_ok_and(|target| target.starts_with("/dev/dri")) { continue; }
        let Some(info) = file.file_name().and_then(|number| text(folder.join("fdinfo").join(number))) else { continue };
        add_engines(&info, &mut seen, &mut engines);
    }
    engines.into_values().max().unwrap_or(0) // the busiest kind of engine, as on Windows
}

fn add_engines(info: &str, seen: &mut HashSet<String>, engines: &mut HashMap<String, u64>) {
    let pairs: Vec<(&str, &str)> = info.lines().filter_map(|line| line.split_once(':')).map(|(k, v)| (k, v.trim())).collect();
    let find = |key: &str| pairs.iter().find(|(k, _)| *k == key).map_or("", |&(_, v)| v);
    // The same card opened twice reports the same work twice.
    if !seen.insert(format!("{} {}", find("drm-pdev"), find("drm-client-id"))) { return; }
    for (key, value) in &pairs {
        let Some(engine) = key.strip_prefix("drm-engine-").filter(|e| !e.starts_with("capacity-")) else { continue };
        if let Some(Ok(time)) = value.strip_suffix(" ns").map(str::parse::<u64>) { *engines.entry(engine.to_string()).or_default() += time; }
    }
}

impl Processes {
    pub fn new() -> Processes {
        Processes { clock: None, last: HashMap::new(), cores: std::thread::available_parallelism().map_or(1.0, |n| n.get() as f64) }
    }

    /// CPU and GPU are rates, so they read zero on the first call.
    pub fn sample(&mut self) -> Vec<Usage> {
        let elapsed = self.clock.replace(Instant::now()).map_or(0.0, |clock| clock.elapsed().as_secs_f64());
        let mut usages = Vec::new();
        let mut current = HashMap::new();
        for folder in entries("/proc") {
            let Some(pid) = folder.file_name().and_then(|n| n.to_str()?.parse::<u32>().ok()) else { continue };
            let Some(found) = process(&folder) else { continue };
            if found.memory == 0 { continue; } // the kernel's own threads
            let gpu = gpu_time(&folder);
            let (mut cpu_percent, mut gpu_percent) = (0.0, 0.0);
            if let Some(&(ticks, gpu_before)) = self.last.get(&(pid, found.started)).filter(|_| elapsed > 0.0) {
                cpu_percent = (100.0 * found.ticks.saturating_sub(ticks) as f64 / TICKS / elapsed / self.cores).min(100.0);
                gpu_percent = (100.0 * gpu.saturating_sub(gpu_before) as f64 / 1e9 / elapsed).min(100.0);
            }
            current.insert((pid, found.started), (found.ticks, gpu));
            usages.push(Usage { name: found.name, pid, count: 1, cpu: cpu_percent, memory: found.memory, gpu: gpu_percent });
        }
        self.last = current;
        usages
    }
}

impl Default for Processes { fn default() -> Processes { Processes::new() } }

pub fn describe(usage: &Usage) -> String { usage.name.clone() }

// Ending one of these ends the whole desktop.
const DESKTOP: [&str; 24] = [
    "systemd", "dbus-daemon", "dbus-broker", "dbus-broker-launch", "gnome-shell", "gnome-session-binary", "gnome-session-service",
    "mutter", "gjs", "Xwayland", "Xorg", "kwin_wayland", "kwin_x11", "plasmashell", "ksmserver", "startplasma-wayland", "sway",
    "Hyprland", "cosmic-comp", "cosmic-session", "xfce4-session", "cinnamon", "pipewire", "wireplumber",
];

/// Whether to offer ending an app: the user's own, and neither Vitals nor the desktop itself.
pub fn can_end(usage: &Usage) -> bool {
    let folder = PathBuf::from(format!("/proc/{}", usage.pid));
    let mine = fs::metadata(&folder).is_ok_and(|info| info.uid() == unsafe { geteuid() });
    let same = process(&folder).is_some_and(|p| p.name == usage.name); // not a reused number
    mine && same && usage.pid > 1 && usage.pid != std::process::id() && !DESKTOP.contains(&usage.name.as_str())
}

/// Asks every process of one app to end. Returns whether all of them could be asked.
pub fn end(name: &str, processes: &[Usage]) -> bool {
    processes.iter().filter(|p| p.name.eq_ignore_ascii_case(name)).fold(true, |all, usage| {
        if !Path::new(&format!("/proc/{}", usage.pid)).exists() { return all; } // already gone
        all & (can_end(usage) && unsafe { kill(usage.pid as i32, TERMINATE) } == 0)
    })
}

/// What this PC is.
pub fn system_info() -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    let mut add = |label: &'static str, value: Option<String>| {
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) { rows.push((label, value)); }
    };
    let release = text("/etc/os-release").unwrap_or_default();
    let cpu = text("/proc/cpuinfo").unwrap_or_default();
    add("Device", text("/sys/class/dmi/id/product_name"));
    add("Processor", cpu.lines().find(|l| l.starts_with("model name")).and_then(|l| Some(l.split_once(':')?.1.trim().to_string())));
    add("Threads", std::thread::available_parallelism().ok().map(|n| n.to_string()));
    for name in gpu::names() { add("Graphics", Some(name)); }
    add("Memory", memory(Path::new("/proc")).map(|(total, _)| format!("{:.1} GB", total as f64 / (1u64 << 30) as f64)));
    add("System", release.lines().find_map(|l| Some(l.strip_prefix("PRETTY_NAME=")?.trim_matches('"').to_string())));
    add("Kernel", text("/proc/sys/kernel/osrelease"));
    rows
}

pub fn uptime() -> String {
    let seconds = text("/proc/uptime").and_then(|t| t.split_whitespace().next()?.parse::<f64>().ok()).unwrap_or(0.0);
    let minutes = seconds as u64 / 60;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    if days > 0 { format!("{days}d {hours}h") }
    else if hours > 0 { format!("{hours}h {minutes}m") }
    else { format!("{minutes}m") }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::Duration;

    /// A pretend /proc or /sys, removed again at the end.
    pub struct Tree(pub PathBuf);

    impl Tree {
        pub fn new(name: &str, files: &[(&str, &str)]) -> Tree {
            let tree = Tree(std::env::temp_dir().join(format!("vitals-{name}-{}", std::process::id())));
            for (path, content) in files { tree.write(path, content); }
            tree
        }

        pub fn write(&self, path: &str, content: &str) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("{content}\n")).unwrap();
        }
    }

    impl Drop for Tree { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    fn laptop(name: &str) -> (Tree, Sensors) {
        let tree = Tree::new(name, &[
            ("proc/stat", "cpu  1000 0 500 8000 500 0 0 0 0 0\ncpu0 1 1 1 1"),
            ("proc/meminfo", "MemTotal:       16777216 kB\nMemFree: 1 kB\nMemAvailable:    4194304 kB"),
            ("proc/net/dev", "Inter-| Receive | Transmit\n face |bytes packets\n    lo: 999 1 0 0 0 0 0 0 999 1 0 0 0 0 0 0\n  wlan0: 1000 1 0 0 0 0 0 0 500 1 0 0 0 0 0 0\n  tun0: 7777 1 0 0 0 0 0 0 7777 1 0 0 0 0 0 0"),
            ("proc/diskstats", " 259 0 nvme0n1 10 0 100 5 10 0 100 5 0 50 10 0 0\n 259 1 nvme0n1p1 10 0 100 5 10 0 100 5 0 50 10 0 0\n 7 0 loop0 1 0 8 0 0 0 0 0 0 9999 0"),
            ("sys/class/net/wlan0/device/vendor", "x"), ("sys/block/nvme0n1/device/model", "x"),
            ("sys/devices/system/cpu/cpufreq/policy0/scaling_cur_freq", "4000000"),
            ("sys/devices/system/cpu/cpufreq/policy1/scaling_cur_freq", "2000000"),
            ("sys/class/hwmon/hwmon0/name", "nvme"), ("sys/class/hwmon/hwmon0/temp1_input", "33000"),
            ("sys/class/hwmon/hwmon1/name", "k10temp"), ("sys/class/hwmon/hwmon1/temp1_label", "Tctl"),
            ("sys/class/hwmon/hwmon1/temp1_input", "72125"), ("sys/class/hwmon/hwmon1/temp3_input", "90000"),
            ("sys/class/power_supply/AC/type", "Mains"), ("sys/class/power_supply/mouse/type", "Battery"),
            ("sys/class/power_supply/mouse/scope", "Device"), ("sys/class/power_supply/mouse/capacity", "5"),
            ("sys/class/power_supply/BAT1/type", "Battery"), ("sys/class/power_supply/BAT1/capacity", "81"),
            ("sys/class/power_supply/BAT1/status", "Discharging"),
        ]);
        let sensors = Sensors::at(tree.0.join("proc"), tree.0.join("sys"));
        (tree, sensors)
    }

    #[test]
    fn reads_a_laptop() {
        let (tree, mut sensors) = laptop("laptop");
        let all = Metrics::of(&Metric::ALL);
        let first = sensors.read(all, None);
        assert_eq!((first.cpu_percent, first.net_down, first.disk_percent), (None, None, None), "no rates from a single look");
        assert_eq!((first.cpu_ghz, first.ram_percent, first.ram_used_gb), (Some(3.0), Some(75), Some(12.0)));
        assert_eq!((first.system_temp, first.battery_percent, first.charging), (Some(72), Some(81), false), "not the mouse's battery");
        assert_eq!((first.gpu_percent, first.cpu_watts), (None, None));

        tree.write("proc/stat", "cpu  1200 0 600 8600 600 0 0 0 0 0"); // 300 busy of 1000
        tree.write("proc/net/dev", "  wlan0: 101000 1 0 0 0 0 0 0 50500 1 0 0 0 0 0 0\n  tun0: 9999999 1 0 0 0 0 0 0 9999999 1 0 0 0 0 0 0");
        tree.write("proc/diskstats", " 259 0 nvme0n1 10 0 300 5 10 0 300 5 0 90 10 0 0");
        std::thread::sleep(Duration::from_millis(200));
        let now = sensors.read(all, None);
        assert_eq!(now.cpu_percent, Some(30));
        let (down, up) = (now.net_down.unwrap(), now.net_up.unwrap());
        assert!((200_000.0..=500_500.0).contains(&down) && (down / up - 2.0).abs() < 0.01, "100 KB in a fifth of a second: {down} {up}");
        assert!((5..=20).contains(&now.disk_percent.unwrap()), "40 ms busy in a fifth of a second: {:?}", now.disk_percent);
        assert!(now.disk_rate.unwrap() > 0.0);
        assert!(sensors.read(Metrics::of(&[Metric::Cpu]), None).net_down.is_none());
    }

    #[test]
    fn an_empty_machine_has_no_readings() {
        let mut sensors = Sensors::at("/nowhere".into(), "/nowhere".into());
        sensors.read(Metrics::of(&Metric::ALL), None);
        assert_eq!(sensors.read(Metrics::of(&Metric::ALL), None), Reading::default());
    }

    #[test]
    fn gpu_time_is_counted_once_per_client() {
        let (mut seen, mut engines) = (HashSet::new(), HashMap::new());
        let info = "pos: 0\ndrm-driver: amdgpu\ndrm-pdev: 0000:03:00.0\ndrm-client-id: 7\ndrm-engine-gfx: 1500 ns\ndrm-engine-capacity-gfx: 2\ndrm-engine-enc: 20 ns";
        add_engines(info, &mut seen, &mut engines);
        add_engines(info, &mut seen, &mut engines);
        add_engines(&info.replace("id: 7", "id: 8"), &mut seen, &mut engines);
        assert_eq!((engines["gfx"], engines["enc"], engines.len()), (3000, 40, 2));
    }

    #[test]
    fn live_readings() {
        let mut sensors = Sensors::new();
        sensors.read(Metrics::of(&Metric::ALL), None);
        std::thread::sleep(Duration::from_millis(500));
        let now = sensors.read(Metrics::of(&Metric::ALL), None);
        println!("{now:?}\n{:?}", available());
        for (label, value) in system_info() { println!("  {label}: {value}"); }
        assert!(matches!(now.cpu_percent, Some(0..=100)) && now.ram_used_gb < now.ram_total_gb);
    }

    #[test]
    fn a_busy_program_is_measured_and_can_be_ended() {
        let mut busy = std::process::Command::new("sh").args(["-c", "while :; do :; done"]).spawn().unwrap();
        let mut processes = Processes::new();
        processes.sample();
        std::thread::sleep(Duration::from_millis(1000));
        let all = processes.sample();
        let found = all.iter().find(|u| u.pid == busy.id()).unwrap().clone();
        let one_core = 100.0 / processes.cores;
        assert!(found.cpu > one_core * 0.5 && found.cpu < one_core * 1.3, "{found:?}, one core is {one_core}");
        assert!(all.iter().all(|u| u.memory > 0 && (0.0..=100.0).contains(&u.cpu)));

        assert!(!can_end(&Usage { pid: 1, name: "systemd".into(), ..found.clone() }));
        assert!(!can_end(&Usage { pid: std::process::id(), ..found.clone() }));
        assert!(!can_end(&Usage { name: "other".into(), ..found.clone() }), "the number now belongs to another program");
        assert!(can_end(&found) && end(&found.name.to_uppercase(), std::slice::from_ref(&found)));
        assert!(!busy.wait().unwrap().success());
        assert!(end(&found.name, std::slice::from_ref(&found)), "already gone is fine");
    }
}
