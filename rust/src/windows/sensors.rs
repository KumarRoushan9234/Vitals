//! Readings, per-app usage and what this PC is, asked straight from Windows.
use crate::gpu::Gpu;
use crate::logic::Usage;
use crate::reading::{Metric, Metrics, Reading};
use crate::win::*;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::Instant;

const PDH_DOUBLE: u32 = 0x200;
const PDH_MORE_DATA: u32 = 0x8000_07D2;
const PDH_NOCAP100: u32 = 0x8000; // turbo speeds read above 100%

/// A question Windows answers from its performance counters. Asking costs little; keeping it open costs memory,
/// so only what is on show stays open.
struct Counter { query: Handle, counters: Vec<Handle> }

impl Counter {
    fn open(paths: &[&str]) -> Option<Counter> {
        let mut counter = Counter { query: 0, counters: Vec::new() };
        unsafe {
            if PdhOpenQueryW(null(), 0, &mut counter.query) != 0 { return None; }
            for path in paths {
                let mut handle = 0;
                if PdhAddEnglishCounterW(counter.query, wide(path).as_ptr(), 0, &mut handle) != 0 { return None; }
                counter.counters.push(handle);
            }
        }
        // Rates need something to compare the next read against.
        counter.collect();
        Some(counter)
    }

    fn collect(&self) -> bool { unsafe { PdhCollectQueryData(self.query) == 0 } }

    fn number(&self, index: usize) -> Option<f64> {
        let mut value = PDH_VALUE { status: 0, number: 0.0 };
        let status = unsafe {
            PdhGetFormattedCounterValue(self.counters[index], PDH_DOUBLE | PDH_NOCAP100, null_mut(), &mut value)
        };
        (status == 0).then_some(value.number)
    }

    /// Every instance behind a counter with a * in its path.
    fn each(&self, index: usize) -> Vec<(String, f64)> {
        let (mut bytes, mut count) = (0u32, 0u32);
        let format = PDH_DOUBLE | PDH_NOCAP100;
        unsafe {
            if PdhGetFormattedCounterArrayW(self.counters[index], format, &mut bytes, &mut count, null_mut()) != PDH_MORE_DATA {
                return Vec::new();
            }
            let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
            if PdhGetFormattedCounterArrayW(self.counters[index], format, &mut bytes, &mut count, buffer.as_mut_ptr().cast()) != 0 {
                return Vec::new();
            }
            std::slice::from_raw_parts(buffer.as_ptr().cast::<PDH_ITEM>(), count as usize).iter()
                .filter(|item| item.value.status <= 1) // valid, or valid and new
                .map(|item| {
                    let length = (0..).take_while(|&at| *item.name.add(at) != 0).count();
                    (String::from_utf16_lossy(std::slice::from_raw_parts(item.name, length)), item.value.number)
                }).collect()
        }
    }
}

impl Drop for Counter { fn drop(&mut self) { unsafe { PdhCloseQuery(self.query); } } }

fn open_thermal() -> Option<Counter> { Counter::open(&[r"\Thermal Zone Information(*)\High Precision Temperature"]) }
fn open_power() -> Option<Counter> { Counter::open(&[r"\Energy Meter(*)\Power"]) }

// The hottest zone the maker of this PC tells Windows about. It is near the processor, not inside it.
fn hottest(thermal: &Counter) -> Option<i32> {
    let celsius = |tenths_kelvin: f64| (tenths_kelvin / 10.0 - 273.15).round() as i32;
    thermal.each(0).iter().map(|&(_, value)| celsius(value)).filter(|t| (1..=125).contains(t)).max()
}

fn package_watts(power: &Counter) -> Option<f64> {
    let packages: Vec<f64> = power.each(0).into_iter()
        .filter(|(name, _)| name.to_lowercase().ends_with("_pkg")).map(|(_, milliwatts)| milliwatts / 1000.0).collect();
    (!packages.is_empty()).then(|| packages.iter().sum())
}

/// Turns ever-growing totals into bytes per second.
#[derive(Default)]
struct Traffic { last: Option<(Instant, u64, u64)> }

impl Traffic {
    fn rate(&mut self, down: u64, up: u64) -> Option<(f64, f64)> {
        let now = Instant::now();
        let (then, last_down, last_up) = self.last.replace((now, down, up))?;
        let seconds = (now - then).as_secs_f64();
        // A total only shrinks when an adapter comes or goes; count that moment as nothing.
        (seconds > 0.0).then(|| (down.saturating_sub(last_down) as f64 / seconds, up.saturating_sub(last_up) as f64 / seconds))
    }
}

// Bytes received and sent by the real adapters. Windows also lists every filter layered on top of them, which
// would count the same bytes again. Offsets follow MIB_IF_ROW2 on 64-bit Windows.
fn network_totals() -> Option<(u64, u64)> {
    const ROW: usize = 1352;
    const FLAGS: usize = 1152; // bit 0: a piece of hardware
    const RECEIVED: usize = 1208;
    const SENT: usize = 1280;
    let mut table: *mut c_void = null_mut();
    unsafe {
        if GetIfTable2(&mut table) != 0 || table.is_null() { return None; }
        let start = table.cast::<u8>();
        let mut totals = (0u64, 0u64);
        for index in 0..*start.cast::<u32>() as usize {
            let row = start.add(8 + index * ROW);
            if *row.add(FLAGS) & 1 == 0 { continue; }
            totals.0 = totals.0.wrapping_add(*row.add(RECEIVED).cast::<u64>());
            totals.1 = totals.1.wrapping_add(*row.add(SENT).cast::<u64>());
        }
        FreeMibTable(table);
        Some(totals)
    }
}

// How full the battery is and whether it is plugged in; None without a battery.
fn battery() -> Option<(i32, bool)> {
    let mut status = SYSTEM_POWER_STATUS::default();
    let known = unsafe { GetSystemPowerStatus(&mut status) } != 0 && status.battery & 128 == 0 && status.percent <= 100;
    known.then_some((status.percent as i32, status.plugged == 1))
}

/// What this PC can show at all. Asked when the popup opens.
pub fn available() -> Metrics {
    let system = open_thermal().is_some_and(|c| hottest(&c).is_some()) || open_power().is_some_and(|c| !c.each(0).is_empty());
    Metrics::of(&Metric::ALL.into_iter().filter(|metric| match metric {
        Metric::System => system,
        Metric::Battery => battery().is_some(),
        _ => true,
    }).collect::<Vec<_>>())
}

pub struct Sensors {
    last_idle: u64,
    last_total: u64,
    speed: Option<Counter>,
    base_mhz: f64,
    gpu: Option<Gpu>,
    gpu_name: Option<String>, // the card `gpu` was opened for
    thermal: Option<Counter>,
    power: Option<Counter>,
    disk: Option<Counter>,
    traffic: Traffic,
}

impl Sensors {
    pub fn new() -> Sensors {
        let base_mhz = reg_number(HKLM, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "~MHz").unwrap_or(0) as f64;
        Sensors {
            last_idle: 0, last_total: 0, speed: Counter::open(&[r"\Processor Information(_Total)\% Processor Performance"]),
            base_mhz, gpu: None, gpu_name: None, thermal: None, power: None, disk: None, traffic: Traffic::default(),
        }
    }

    /// Reads what is wanted and lets go of what is not. Rates are None until there is an earlier read to compare with.
    pub fn read(&mut self, wanted: Metrics, gpu: Option<&str>) -> Reading {
        let mut reading = Reading { cpu_percent: self.cpu_percent(), cpu_ghz: self.cpu_ghz(), ..Reading::default() };
        unsafe {
            let mut status: MEMORYSTATUSEX = zeroed();
            status.length = size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut status) != 0 {
                let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
                reading.ram_percent = Some(status.load as i32);
                reading.ram_total_gb = Some(gb(status.total_phys));
                reading.ram_used_gb = Some(gb(status.total_phys - status.avail_phys));
            }
        }
        if wanted.has(Metric::Gpu) { self.read_gpu(&mut reading, gpu); } else { self.gpu = None; }
        if wanted.has(Metric::System) { self.read_system(&mut reading); } else { (self.thermal, self.power) = (None, None); }
        if wanted.has(Metric::Disk) { self.read_disk(&mut reading); } else { self.disk = None; }
        if wanted.has(Metric::Network) {
            let rate = network_totals().and_then(|(down, up)| self.traffic.rate(down, up));
            (reading.net_down, reading.net_up) = rate.unzip();
        } else { self.traffic = Traffic::default(); }
        if wanted.has(Metric::Battery) {
            if let Some((percent, plugged)) = battery() { (reading.battery_percent, reading.charging) = (Some(percent), plugged); }
        }
        reading
    }

    fn read_gpu(&mut self, reading: &mut Reading, wanted: Option<&str>) {
        if self.gpu.is_none() || self.gpu_name.as_deref() != wanted {
            self.gpu = Gpu::open(wanted);
            self.gpu_name = wanted.map(str::to_string);
        }
        let Some(gpu) = &mut self.gpu else { return };
        let Some(now) = gpu.read() else {
            self.gpu = None; // stale after a driver update or reset; open again next time
            return;
        };
        reading.gpu_percent = now.percent;
        reading.gpu_temp = now.temp;
        if gpu.memory_total > 0 {
            reading.gpu_memory_used_mb = Some(now.memory_used >> 20);
            reading.gpu_memory_total_mb = Some(gpu.memory_total >> 20);
        }
    }

    fn read_system(&mut self, reading: &mut Reading) {
        if self.thermal.is_none() { self.thermal = open_thermal(); }
        if self.power.is_none() { self.power = open_power(); }
        reading.system_temp = self.thermal.as_ref().filter(|c| c.collect()).and_then(hottest);
        reading.cpu_watts = self.power.as_ref().filter(|c| c.collect()).and_then(package_watts);
    }

    fn read_disk(&mut self, reading: &mut Reading) {
        let Some(disk) = &self.disk else {
            self.disk = Counter::open(&[r"\PhysicalDisk(_Total)\% Idle Time", r"\PhysicalDisk(_Total)\Disk Bytes/sec"]);
            return;
        };
        if !disk.collect() { return; }
        reading.disk_percent = disk.number(0).map(|idle| (100.0 - idle).round().clamp(0.0, 100.0) as i32);
        reading.disk_rate = disk.number(1);
    }

    fn cpu_percent(&mut self) -> Option<i32> {
        let (mut idle, mut kernel, mut user) = (0, 0, 0);
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 { return None; }
        let total = kernel + user; // kernel time already includes idle time
        let first = self.last_total == 0;
        let total_delta = total.saturating_sub(self.last_total);
        let idle_delta = idle.saturating_sub(self.last_idle);
        (self.last_total, self.last_idle) = (total, idle);
        if first || total_delta == 0 { return None; }
        Some((100.0 * total_delta.saturating_sub(idle_delta) as f64 / total_delta as f64).round() as i32)
    }

    // The same figure Task Manager shows: the base clock scaled by how fast the cores are running.
    fn cpu_ghz(&self) -> Option<f64> {
        let speed = self.speed.as_ref().filter(|c| c.collect() && self.base_mhz > 0.0)?;
        speed.number(0).map(|percent| self.base_mhz * percent / 100.0 / 1000.0)
    }
}

impl Default for Sensors { fn default() -> Sensors { Sensors::new() } }

/// Samples every process. Lives only while the panel is open.
pub struct Processes {
    clock: Option<Instant>,
    last_cpu: HashMap<u64, i64>,
    gpu: Option<Counter>,
    cores: f64,
}

impl Processes {
    pub fn new() -> Processes {
        let gpu = Counter::open(&[r"\GPU Engine(*)\Utilization Percentage"]);
        Processes { clock: None, last_cpu: HashMap::new(), gpu, cores: unsafe { GetActiveProcessorCount(0xFFFF) } as f64 }
    }

    /// CPU and GPU are rates, so they read zero on the first call.
    pub fn sample(&mut self) -> Vec<Usage> {
        let gpu = self.sample_gpu();
        let elapsed = self.clock.map_or(0.0, |clock| clock.elapsed().as_nanos() as f64 / 100.0) * self.cores;
        self.clock = Some(Instant::now());

        // u64 storage keeps the records aligned.
        let mut buffer = vec![0u64; 1 << 16];
        let mut needed = 0u32;
        let mut status = 0;
        for _ in 0..4 {
            status = unsafe { NtQuerySystemInformation(5, buffer.as_mut_ptr().cast(), (buffer.len() * 8) as u32, &mut needed) };
            if status != 0xC000_0004u32 as i32 { break; }
            buffer.resize((needed as usize + (1 << 16)) / 8, 0);
        }
        let mut usages = Vec::new();
        let mut cpu = HashMap::new();
        if status != 0 { return usages; }

        // Offsets of SYSTEM_PROCESS_INFORMATION on 64-bit Windows.
        let mut entry = buffer.as_ptr().cast::<u8>();
        loop {
            unsafe {
                let long = |at: usize| *(entry.add(at) as *const i64);
                let pid = long(80) as u32;
                let name = *(entry.add(64) as *const *const u16);
                if pid != 0 && !name.is_null() {
                    let key = long(32) as u64 ^ ((pid as u64) << 40); // creation time guards pid reuse
                    let busy = long(40) + long(48);
                    cpu.insert(key, busy);
                    let length = *(entry.add(56) as *const u16) as usize / 2;
                    let file = String::from_utf16_lossy(std::slice::from_raw_parts(name, length));
                    let stem = file.rfind('.').map_or(file.as_str(), |dot| &file[..dot]).to_string();
                    let percent = match self.last_cpu.get(&key) {
                        Some(before) if elapsed > 0.0 => (100.0 * (busy - before) as f64 / elapsed).min(100.0),
                        _ => 0.0,
                    };
                    usages.push(Usage { name: stem, pid, count: 1, cpu: percent, memory: long(8),
                                        gpu: gpu.get(&pid).copied().unwrap_or(0.0) });
                }
                let next = *(entry as *const u32);
                if next == 0 { break; }
                entry = entry.add(next as usize);
            }
        }
        self.last_cpu = cpu;
        usages
    }

    // Per process: add up each engine type, then take the busiest one.
    fn sample_gpu(&self) -> HashMap<u32, f64> {
        let mut result = HashMap::new();
        let Some(gpu) = self.gpu.as_ref().filter(|c| c.collect()) else { return result };
        let mut engines: HashMap<(u32, String), f64> = HashMap::new();
        for (name, percent) in gpu.each(0) {
            let Some(kind) = name.find("engtype_") else { continue };
            let Some(Ok(pid)) = name.split('_').nth(1).map(str::parse::<u32>) else { continue };
            let sum = engines.entry((pid, name[kind..].to_string())).or_insert(0.0);
            *sum += percent;
            let best = result.entry(pid).or_insert(0.0);
            *best = sum.max(*best).min(100.0);
        }
        result
    }
}

impl Default for Processes { fn default() -> Processes { Processes::new() } }

/// The product name from the program file; protected processes keep their process name.
pub fn describe(usage: &Usage) -> String {
    match usage.name.as_str() {
        "dwm" => "Desktop Window Manager".into(),
        "csrss" => "Client Server Runtime".into(),
        _ => file_description(usage.pid).unwrap_or_else(|| usage.name.clone()),
    }
}

// Closes itself, so no way out of a function can leak it.
struct Process(Handle);

impl Process {
    fn open(pid: u32, access: u32) -> Option<Process> {
        let handle = unsafe { OpenProcess(access | QUERY_LIMITED, 0, pid) };
        (handle != 0).then_some(Process(handle))
    }

    fn path(&self) -> Option<String> {
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        (unsafe { QueryFullProcessImageNameW(self.0, 0, path.as_mut_ptr(), &mut length) } != 0).then(|| narrow(&path))
    }
}

impl Drop for Process { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }

const QUERY_LIMITED: u32 = 0x1000;
const TERMINATE: u32 = 0x1;

/// Whether to offer ending an app: not Vitals, nor anything that belongs to Windows or hides from us.
pub fn can_end(usage: &Usage) -> bool { Process::open(usage.pid, 0).is_some_and(|p| endable(usage, &p)) }

fn endable(usage: &Usage, process: &Process) -> bool {
    let mut windows = [0u16; 260];
    unsafe { GetWindowsDirectoryW(windows.as_mut_ptr(), 260); }
    let Some(path) = process.path().map(|path| path.to_lowercase()) else { return false };
    let file = path.rsplit('\\').next().unwrap_or_default();
    let same = file.rfind('.').map_or(file, |dot| &file[..dot]) == usage.name.to_lowercase(); // not a reused number
    same && usage.pid != std::process::id() && !path.starts_with(&format!("{}\\", narrow(&windows).to_lowercase()))
}

/// Ends every process of one app. Returns whether all of them went.
pub fn end(name: &str, processes: &[Usage]) -> bool {
    processes.iter().filter(|p| p.name.eq_ignore_ascii_case(name)).fold(true, |all, usage| {
        let Some(process) = Process::open(usage.pid, TERMINATE) else {
            return all && Process::open(usage.pid, 0).is_none(); // already gone is fine, refused is not
        };
        all & (endable(usage, &process) && unsafe { TerminateProcess(process.0, 1) } != 0)
    })
}

fn file_description(pid: u32) -> Option<String> {
    let path = wide(&Process::open(pid, 0)?.path()?);
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        if size == 0 { return None; }
        let mut block = vec![0u64; (size as usize).div_ceil(8)];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, block.as_mut_ptr().cast()) == 0 { return None; }
        let query = |name: &str| {
            let mut value: *const c_void = null();
            let mut length = 0u32;
            (VerQueryValueW(block.as_ptr().cast(), wide(name).as_ptr(), &mut value, &mut length) != 0 && length > 0)
                .then_some((value, length))
        };
        let own = query(r"\VarFileInfo\Translation")
            .map(|(value, _)| { let pair = value as *const u16; format!("{:04x}{:04x}", *pair, *pair.add(1)) });
        for language in own.into_iter().chain(["040904b0".into(), "040904e4".into(), "04090000".into()]) {
            if let Some((value, length)) = query(&format!(r"\StringFileInfo\{language}\FileDescription")) {
                let text = narrow(std::slice::from_raw_parts(value as *const u16, length as usize));
                if !text.trim().is_empty() { return Some(text.trim().to_string()); }
            }
        }
        None
    }
}

/// What this PC is, from the registry and user32, which is far cheaper than WMI.
pub fn system_info() -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    let cpu_key = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
    let windows = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let mut add = |label: &'static str, value: Option<String>| {
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) { rows.push((label, value.trim().to_string())); }
    };
    add("Device", reg_string(HKLM, r"HARDWARE\DESCRIPTION\System\BIOS", "SystemProductName"));
    add("Processor", reg_string(HKLM, cpu_key, "ProcessorNameString"));
    add("Threads", Some(unsafe { GetActiveProcessorCount(0xFFFF) }.to_string()));
    for adapter in adapters() { add("Graphics", Some(adapter.replace("(TM)", ""))); }
    unsafe {
        let mut status: MEMORYSTATUSEX = zeroed();
        status.length = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) != 0 {
            add("Memory", Some(format!("{:.1} GB", status.total_phys as f64 / (1u64 << 30) as f64)));
        }
    }
    // The registry still says "Windows 10" on Windows 11, so go by the build number.
    add("Windows", reg_string(HKLM, windows, "CurrentBuild").and_then(|b| b.parse::<u32>().ok()).map(|build| {
        let name = if build >= 22000 { "Windows 11" } else { "Windows 10" };
        let version = reg_string(HKLM, windows, "DisplayVersion").unwrap_or_default();
        format!("{name} {version} ({build})")
    }));
    rows
}

fn adapters() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    unsafe {
        let mut device: DISPLAY_DEVICEW = zeroed();
        device.size = size_of::<DISPLAY_DEVICEW>() as u32;
        let mut index = 0;
        while EnumDisplayDevicesW(null(), index, &mut device, 0) != 0 {
            let name = narrow(&device.description);
            let real = device.flags & 1 != 0 || name.contains("NVIDIA") || name.contains("AMD");
            if real && !names.contains(&name) { names.push(name); }
            index += 1;
        }
    }
    names
}

pub fn uptime() -> String {
    let minutes = unsafe { GetTickCount64() } / 60_000;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    if days > 0 { format!("{days}d {hours}h") }
    else if hours > 0 { format!("{hours}h {minutes}m") }
    else { format!("{minutes}m") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{top, SortBy};
    use std::time::Duration;

    #[test]
    fn live_readings() {
        let everything = Metrics::of(&Metric::ALL);
        let mut sensors = Sensors::new();
        assert_eq!(sensors.read(everything, None).cpu_percent, None, "no rate from a single sample");
        std::thread::sleep(Duration::from_millis(1100));
        let now = sensors.read(everything, None);
        println!("{now:?}\n{:?}", available());
        assert!(matches!(now.cpu_percent, Some(0..=100)));
        assert!(now.cpu_ghz.is_some_and(|ghz| ghz > 0.3 && ghz < 7.0));
        assert!(now.ram_used_gb.unwrap() > 0.0 && now.ram_used_gb <= now.ram_total_gb);
        assert!(now.gpu_temp.is_none_or(|t| (10..120).contains(&t)));
        assert!(now.net_down.is_some_and(|rate| rate >= 0.0) && now.net_up.is_some());
        assert!(now.disk_percent.is_none_or(|p| (0..=100).contains(&p)));
        assert!(now.battery_percent.is_none_or(|p| (0..=100).contains(&p)));
        assert!(now.system_temp.is_none_or(|t| (1..=125).contains(&t)));
        assert!(now.cpu_watts.is_none_or(|w| (0.0..500.0).contains(&w)));

        let little = sensors.read(Metrics::of(&[Metric::Cpu]), None);
        assert!(little.gpu_percent.is_none() && little.net_down.is_none(), "only what is asked for");
        assert!(sensors.gpu.is_none() && sensors.disk.is_none() && sensors.thermal.is_none(), "and the rest is let go");
    }

    #[test]
    fn each_card_can_be_chosen() {
        for name in crate::gpu::names() {
            let mut sensors = Sensors::new();
            sensors.read(Metrics::default(), Some(&name));
            std::thread::sleep(Duration::from_millis(300));
            let now = sensors.read(Metrics::default(), Some(&name));
            println!("{name}: {:?} {:?} {:?}", now.gpu_percent, now.gpu_temp, now.gpu_memory_total_mb);
            assert!(now.gpu_percent.is_some());
        }
    }

    // Ends a copy of a harmless program that this test starts itself, from outside the Windows folder.
    #[test]
    fn ends_only_what_it_may() {
        let named = |name: &str, pid| Usage { name: name.into(), pid, count: 1, cpu: 0.0, memory: 0, gpu: 0.0 };
        let system = std::path::PathBuf::from(std::env::var("SystemRoot").unwrap()).join(r"System32\PING.EXE");
        let copy = std::env::temp_dir().join("vitalsendtest.exe");
        std::fs::copy(&system, &copy).unwrap();
        let start = |program: &std::path::Path| std::process::Command::new(program).args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null()).spawn().unwrap();
        let (mut mine, mut windows) = (start(&copy), start(&system));

        let protected = named("PING", windows.id());
        assert!(!can_end(&protected) && !end("PING", &[protected]), "programs that belong to Windows are left alone");
        assert!(windows.try_wait().unwrap().is_none());
        assert!(!can_end(&named("other", mine.id())), "the number now belongs to another program");
        assert!(!can_end(&named("vitals", std::process::id())));
        let usage = named("VitalsEndTest", mine.id());
        assert!(can_end(&usage) && end("vitalsendtest", &[usage.clone(), named("PING", windows.id())]));
        mine.wait().unwrap();
        assert!(windows.try_wait().unwrap().is_none(), "only the app that was named");
        windows.kill().unwrap();
        windows.wait().unwrap();
        std::fs::remove_file(&copy).unwrap();
    }

    #[test]
    fn live_processes() {
        let mut processes = Processes::new();
        processes.sample();
        std::thread::sleep(Duration::from_millis(500));
        let watch = Instant::now();
        let all = processes.sample();
        let list = top(&all, SortBy::Memory, 10);
        println!("sample took {:?}", watch.elapsed());
        for u in &list { println!("  {} x{}: {}MB cpu={:.1}% gpu={:.0}%", describe(u), u.count, u.memory >> 20, u.cpu, u.gpu); }
        assert_eq!(list.len(), 10);
        assert!(list[0].memory > 0 && list.iter().all(|u| (0.0..=100.5).contains(&u.cpu) && (0.0..=100.0).contains(&u.gpu)));

        processes.sample();
        let spin = Instant::now();
        while spin.elapsed() < Duration::from_millis(500) { std::hint::spin_loop(); }
        let me = processes.sample().into_iter().find(|u| u.pid == std::process::id()).unwrap();
        let one_core = 100.0 / processes.cores;
        // Other tests run in this process too, so allow a few cores' worth above one.
        assert!(me.cpu > one_core * 0.6 && me.cpu < one_core * 4.0, "own cpu {} one core {one_core}", me.cpu);
    }

    #[test]
    fn pc_details() {
        let rows = system_info();
        for (label, value) in &rows { println!("  {label}: {value}"); }
        assert!(rows.len() >= 5 && uptime().len() > 1);
    }
}
