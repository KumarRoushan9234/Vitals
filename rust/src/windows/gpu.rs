//! The graphics cards, read the way Task Manager does: straight from Windows, with no vendor library.
//! Offsets follow d3dkmthk.h on 64-bit Windows.
use crate::win::narrow;
use std::time::Instant;

const STATISTICS_WORDS: usize = 101; // 808 bytes
const RESULT: usize = 24;
const ID: usize = 800;
const ADAPTER: u32 = 0;
const SEGMENT: u32 = 3;
const NODE: u32 = 5;
const SEGMENT_SIZE_INFO: u32 = 3;
const REGISTRY_INFO: u32 = 8;
const ADAPTER_TYPE_INFO: u32 = 15;
const PERF_DATA_INFO: u32 = 62;
const CAN_RENDER: u32 = 1;
const IS_SOFTWARE: u32 = 4;
const SWEEP_EVERY: u32 = 8; // reads between looks at engines that have never run

#[repr(C)] #[derive(Clone, Copy, Default)]
struct AdapterInfo { handle: u32, luid: [u32; 2], sources: u32, preferred: i32 }
#[repr(C)] struct AdapterList { count: u32, adapters: *mut AdapterInfo }
#[repr(C)] struct AdapterQuery { handle: u32, kind: u32, data: *mut u8, size: u32 }

#[link(name = "gdi32")]
extern "system" {
    fn D3DKMTEnumAdapters2(list: *mut AdapterList) -> i32;
    fn D3DKMTQueryAdapterInfo(query: *const AdapterQuery) -> i32;
    fn D3DKMTQueryStatistics(statistics: *mut u64) -> i32;
    fn D3DKMTCloseAdapter(handle: *const u32) -> i32;
}

fn query<T>(handle: u32, kind: u32, data: &mut T) -> bool {
    let query = AdapterQuery { handle, kind, data: (data as *mut T).cast(), size: std::mem::size_of::<T>() as u32 };
    unsafe { D3DKMTQueryAdapterInfo(&query) == 0 }
}

// Every real graphics card, the one with the most memory of its own first: that is the discrete card when
// there is one. Handles that are not wanted must be closed.
fn cards() -> Vec<(AdapterInfo, String, u64)> {
    let mut adapters = [AdapterInfo::default(); 16];
    let mut list = AdapterList { count: adapters.len() as u32, adapters: adapters.as_mut_ptr() };
    if unsafe { D3DKMTEnumAdapters2(&mut list) } != 0 { return Vec::new(); }
    let mut cards = Vec::new();
    for adapter in &adapters[..(list.count as usize).min(adapters.len())] {
        let mut kind = 0u32;
        let mut sizes = [0u64; 3];
        let mut names = [0u16; 4 * 260]; // the card's name, then three we do not need
        let real = query(adapter.handle, ADAPTER_TYPE_INFO, &mut kind)
            && kind & CAN_RENDER != 0 && kind & IS_SOFTWARE == 0
            && query(adapter.handle, SEGMENT_SIZE_INFO, &mut sizes);
        if !real { close(adapter); continue; }
        query(adapter.handle, REGISTRY_INFO, &mut names);
        cards.push((*adapter, narrow(&names[..260]).replace("(TM)", ""), sizes[0]));
    }
    cards.sort_by_key(|&(_, _, memory)| std::cmp::Reverse(memory));
    cards
}

fn close(adapter: &AdapterInfo) { unsafe { D3DKMTCloseAdapter(&adapter.handle); } }

/// The names to choose from, the default one first.
pub fn names() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (adapter, name, _) in cards() {
        close(&adapter);
        if !name.is_empty() && !names.contains(&name) { names.push(name); }
    }
    names
}

// One statistics record; `id` picks the engine or memory segment.
struct Statistics([u64; STATISTICS_WORDS]);

impl Statistics {
    fn query(kind: u32, luid: [u32; 2], id: u32) -> Option<Statistics> {
        let mut record = Statistics([0; STATISTICS_WORDS]);
        record.0[0] = kind as u64 | (luid[0] as u64) << 32;
        record.0[1] = luid[1] as u64;
        record.0[ID / 8] = id as u64;
        (unsafe { D3DKMTQueryStatistics(record.0.as_mut_ptr()) } == 0).then_some(record)
    }

    fn long(&self, at: usize) -> u64 { self.0[(RESULT + at) / 8] }
    fn int(&self, at: usize) -> u32 { (self.long(at) >> ((RESULT + at) % 8 * 8)) as u32 }
}

pub struct Now {
    pub percent: Option<i32>,
    pub temp: Option<i32>,
    pub memory_used: u64,
}

pub struct Gpu {
    handle: u32,
    luid: [u32; 2],
    segments: u32,
    last_busy: Vec<u64>,
    clock: Option<Instant>,
    reads: u32,
    pub memory_total: u64, // dedicated video memory in bytes
}

impl Gpu {
    /// The named card, or the first when it is gone or none was named.
    pub fn open(wanted: Option<&str>) -> Option<Gpu> {
        let cards = cards();
        let chosen = cards.iter().position(|(_, name, _)| Some(name.as_str()) == wanted).unwrap_or(0);
        for (index, (adapter, _, _)) in cards.iter().enumerate() { if index != chosen { close(adapter); } }
        let &(adapter, _, memory_total) = cards.get(chosen)?;
        let record = Statistics::query(ADAPTER, adapter.luid, 0)?;
        let (segments, nodes) = (record.int(0), record.int(4));
        Some(Gpu { handle: adapter.handle, luid: adapter.luid, segments, last_busy: vec![0; nodes as usize],
                   clock: None, reads: 0, memory_total })
    }

    /// None means the handle has gone stale, so open again.
    pub fn read(&mut self) -> Option<Now> {
        let mut perf = [0u64; 8]; // D3DKMT_ADAPTER_PERFDATA; the temperature is its last field but one
        let mut answered = query(self.handle, PERF_DATA_INFO, &mut perf); // some cards have no temperature to give
        let deci_degrees = perf[7] as u32;
        let temp = (deci_degrees > 0).then(|| ((deci_degrees + 5) / 10) as i32);

        // Usage is the busiest engine's share of the time since the last read.
        let elapsed = self.clock.map_or(0.0, |clock| clock.elapsed().as_nanos() as f64 / 100.0);
        self.clock = Some(Instant::now());
        let mut busiest = 0.0f64;
        // Asking about an engine costs time and most are never used, so look at those only now and then.
        let sweep = self.reads.is_multiple_of(SWEEP_EVERY);
        self.reads = self.reads.wrapping_add(1);
        for (node, last) in self.last_busy.iter_mut().enumerate() {
            if *last == 0 && !sweep { continue; }
            let Some(record) = Statistics::query(NODE, self.luid, node as u32) else { continue };
            answered = true;
            let busy = record.long(0);
            if elapsed > 0.0 { busiest = busiest.max((busy.wrapping_sub(*last) as i64).max(0) as f64 / elapsed); }
            *last = busy;
        }
        if !answered { return None; }
        let percent = (elapsed > 0.0).then(|| (100.0 * busiest).round().min(100.0) as i32);

        let memory_used = (0..self.segments)
            .filter_map(|segment| Statistics::query(SEGMENT, self.luid, segment))
            .filter(|record| record.int(40) == 0) // not borrowed from system memory
            .map(|record| record.long(16))
            .sum();
        Some(Now { percent, temp, memory_used })
    }
}

impl Drop for Gpu {
    fn drop(&mut self) { unsafe { D3DKMTCloseAdapter(&self.handle); } }
}
