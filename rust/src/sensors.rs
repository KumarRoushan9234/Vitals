//! Readings, per-app usage and what this PC is. None means "this machine cannot tell us", never zero.
use crate::gpu::Gpu;
use crate::logic::Usage;
use crate::win::*;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::Instant;

const PDH_DOUBLE: u32 = 0x200;
const PDH_NOCAP100: u32 = 0x8000; // turbo speeds read above 100%

#[derive(Clone, Copy, Default, Debug)]
pub struct Reading {
    pub cpu_percent: Option<i32>,
    pub cpu_ghz: Option<f64>,
    pub gpu_percent: Option<i32>,
    pub gpu_temp: Option<i32>,
    pub gpu_memory_used_mb: Option<u64>,
    pub gpu_memory_total_mb: Option<u64>,
    pub ram_percent: Option<i32>,
    pub ram_used_gb: Option<f64>,
    pub ram_total_gb: Option<f64>,
}

fn open_counter(path: &str) -> Option<(Handle, Handle)> {
    let (mut query, mut counter) = (0, 0);
    unsafe {
        if PdhOpenQueryW(null(), 0, &mut query) != 0 { return None; }
        if PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut counter) != 0 {
            PdhCloseQuery(query);
            return None;
        }
    }
    Some((query, counter))
}

pub struct Sensors {
    last_idle: u64,
    last_total: u64,
    speed: Option<(Handle, Handle)>,
    base_mhz: f64,
    gpu: Option<Gpu>,
}

impl Sensors {
    pub fn new() -> Sensors {
        let base_mhz = reg_number(HKLM, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "~MHz").unwrap_or(0) as f64;
        let speed = open_counter(r"\Processor Information(_Total)\% Processor Performance");
        // A rate: the next read has something to compare against.
        if let Some((query, _)) = speed { unsafe { PdhCollectQueryData(query); } }
        let mut sensors = Sensors { last_idle: 0, last_total: 0, speed, base_mhz, gpu: Gpu::open() };
        sensors.read(); // usage figures are rates, so take the first sample now
        sensors
    }

    pub fn read(&mut self) -> Reading {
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
        self.read_gpu(&mut reading);
        reading
    }

    fn read_gpu(&mut self, reading: &mut Reading) {
        if self.gpu.is_none() { self.gpu = Gpu::open(); }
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

    fn cpu_percent(&mut self) -> Option<i32> {
        let (mut idle, mut kernel, mut user) = (0, 0, 0);
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 { return None; }
        let total = kernel + user; // kernel time already includes idle time
        let total_delta = total.saturating_sub(self.last_total);
        let idle_delta = idle.saturating_sub(self.last_idle);
        (self.last_total, self.last_idle) = (total, idle);
        if total_delta == 0 { return None; }
        Some((100.0 * total_delta.saturating_sub(idle_delta) as f64 / total_delta as f64).round() as i32)
    }

    // The same figure Task Manager shows: the base clock scaled by how fast the cores are running.
    fn cpu_ghz(&self) -> Option<f64> {
        let (query, counter) = self.speed?;
        let mut value = PDH_VALUE { status: 0, number: 0.0 };
        let ok = unsafe {
            PdhCollectQueryData(query) == 0
                && PdhGetFormattedCounterValue(counter, PDH_DOUBLE | PDH_NOCAP100, null_mut(), &mut value) == 0
        };
        (ok && self.base_mhz > 0.0).then(|| self.base_mhz * value.number / 100.0 / 1000.0)
    }
}

impl Default for Sensors { fn default() -> Sensors { Sensors::new() } }

/// Samples every process. Lives only while the panel is open.
pub struct Processes {
    clock: Option<Instant>,
    last_cpu: HashMap<u64, i64>,
    gpu: Option<(Handle, Handle)>,
    cores: f64,
}

impl Processes {
    pub fn new() -> Processes {
        let gpu = open_counter(r"\GPU Engine(*)\Utilization Percentage");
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
        let Some((query, counter)) = self.gpu else { return result };
        let (mut bytes, mut count) = (0u32, 0u32);
        unsafe {
            if PdhCollectQueryData(query) != 0
                || PdhGetFormattedCounterArrayW(counter, PDH_DOUBLE, &mut bytes, &mut count, null_mut()) != 0x8000_07D2 {
                return result;
            }
            let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
            if PdhGetFormattedCounterArrayW(counter, PDH_DOUBLE, &mut bytes, &mut count, buffer.as_mut_ptr().cast()) != 0 {
                return result;
            }
            let items = std::slice::from_raw_parts(buffer.as_ptr().cast::<PDH_ITEM>(), count as usize);
            let mut engines: HashMap<(u32, String), f64> = HashMap::new();
            for item in items {
                let mut length = 0;
                while *item.name.add(length) != 0 { length += 1; }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.name, length));
                let Some(kind) = name.find("engtype_") else { continue };
                let Some(Ok(pid)) = name.split('_').nth(1).map(str::parse::<u32>) else { continue };
                let sum = engines.entry((pid, name[kind..].to_string())).or_insert(0.0);
                *sum += item.value.number;
                let best = result.entry(pid).or_insert(0.0);
                *best = sum.max(*best).min(100.0);
            }
        }
        result
    }
}

impl Default for Processes { fn default() -> Processes { Processes::new() } }

impl Drop for Processes {
    fn drop(&mut self) {
        if let Some((query, _)) = self.gpu { unsafe { PdhCloseQuery(query); } }
    }
}

/// The product name from the program file; protected processes keep their process name.
pub fn describe(usage: &Usage) -> String {
    match usage.name.as_str() {
        "dwm" => "Desktop Window Manager".into(),
        "csrss" => "Client Server Runtime".into(),
        _ => file_description(usage.pid).unwrap_or_else(|| usage.name.clone()),
    }
}

fn file_description(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(0x1000, 0, pid);
        if process == 0 { return None; }
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length);
        CloseHandle(process);
        if ok == 0 { return None; }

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
        let mut sensors = Sensors::new();
        std::thread::sleep(Duration::from_millis(500));
        let now = sensors.read();
        println!("{now:?}");
        assert!(matches!(now.cpu_percent, Some(0..=100)));
        assert!(now.cpu_ghz.is_some_and(|ghz| ghz > 0.3 && ghz < 7.0));
        assert!(now.ram_used_gb.unwrap() > 0.0 && now.ram_used_gb <= now.ram_total_gb);
        assert!(now.gpu_temp.is_none_or(|t| (10..120).contains(&t)));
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
