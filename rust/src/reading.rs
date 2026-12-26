//! What Vitals can measure, how each reading is worded, and what it remembers about them.
//! None means "this machine cannot tell us", never zero.
use crate::logic;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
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
    pub system_temp: Option<i32>,
    pub cpu_watts: Option<f64>,
    pub net_down: Option<f64>, // bytes per second, like every rate here
    pub net_up: Option<f64>,
    pub disk_percent: Option<i32>,
    pub disk_rate: Option<f64>,
    pub battery_percent: Option<i32>,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric { Cpu, Gpu, Ram, System, Network, Disk, Battery }

pub const METRICS: usize = 7;

impl Metric {
    pub const ALL: [Metric; METRICS] =
        [Metric::Cpu, Metric::Gpu, Metric::Ram, Metric::System, Metric::Network, Metric::Disk, Metric::Battery];

    /// The name in the settings file.
    pub fn key(self) -> &'static str {
        ["cpu", "gpu", "ram", "system", "network", "disk", "battery"][self as usize]
    }

    pub fn label(self) -> &'static str { ["CPU", "GPU", "RAM", "SYS", "NET", "DSK", "BAT"][self as usize] }
}

/// A set of metrics, always listed in the same order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics(u8);

impl Metrics {
    pub const NONE: Metrics = Metrics(0);

    pub fn of(list: &[Metric]) -> Metrics { Metrics(list.iter().fold(0, |bits, &m| bits | 1 << m as u8)) }
    pub fn has(self, metric: Metric) -> bool { self.0 & 1 << metric as u8 != 0 }
    pub fn and(self, other: Metrics) -> Metrics { Metrics(self.0 | other.0) }
    pub fn iter(self) -> impl Iterator<Item = Metric> { Metric::ALL.into_iter().filter(move |&m| self.has(m)) }
    pub fn len(self) -> usize { self.0.count_ones() as usize }
    pub fn is_empty(self) -> bool { self.0 == 0 }

    /// Adds or removes one, but never the last: an empty widget could not be found again.
    pub fn toggled(self, metric: Metric) -> Metrics {
        let next = Metrics(self.0 ^ 1 << metric as u8);
        if next.is_empty() { self } else { next }
    }

    pub fn parse(text: &str) -> Metrics {
        let found: Vec<Metric> = text.split(',').filter_map(|key| Metric::ALL.into_iter().find(|m| m.key() == key.trim())).collect();
        if found.is_empty() { Metrics::default() } else { Metrics::of(&found) }
    }

    pub fn serialize(self) -> String { self.iter().map(Metric::key).collect::<Vec<_>>().join(",") }
}

impl Default for Metrics {
    fn default() -> Metrics { Metrics::of(&[Metric::Cpu, Metric::Gpu, Metric::Ram]) }
}

/// One reading, ready to draw.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Cell {
    pub top: String,
    pub bottom: String,
    pub mini: String,
    pub level: f64, // the bar, 0 to 1
    pub heat: f64,  // 0 calm, 1 as hot as it gets
}

fn or_dash<T>(value: Option<T>, show: impl FnOnce(T) -> String) -> String { value.map_or("—".into(), show) }

/// A rate in at most four characters: 950K, 1.2M, 34M.
pub fn short_rate(bytes: f64) -> String {
    let kilo = bytes / 1024.0;
    let mega = kilo / 1024.0;
    if kilo < 999.5 { format!("{kilo:.0}K") }
    else if mega < 9.95 { format!("{mega:.1}M") }
    else if mega < 999.5 { format!("{mega:.0}M") }
    else { format!("{:.1}G", mega / 1024.0) }
}

impl Reading {
    pub fn cell(&self, metric: Metric) -> Cell {
        let percent = |value| or_dash(value, |v: i32| format!("{v}%"));
        let part = |value: Option<i32>| value.unwrap_or(0) as f64 / 100.0;
        let mini = |value: Option<i32>| or_dash(value, |v| v.to_string());
        let loaded = |value: Option<i32>, bottom: String, heat: f64| Cell {
            top: percent(value), bottom, mini: mini(value), level: part(value).clamp(0.0, 1.0), heat,
        };
        let degrees = |value| or_dash(value, |v: i32| format!("{v}°C"));
        match metric {
            Metric::Cpu => loaded(self.cpu_percent, or_dash(self.cpu_ghz, |v| format!("{v:.1} GHz")),
                                  logic::heat(self.cpu_percent, 50, None)),
            Metric::Gpu => loaded(self.gpu_percent, degrees(self.gpu_temp),
                                  logic::heat(self.gpu_percent, 50, self.gpu_temp)),
            Metric::Ram => loaded(self.ram_percent, or_dash(self.ram_used_gb, |v| format!("{v:.1} GB")),
                                  logic::heat(self.ram_percent, 60, None)),
            Metric::Disk => loaded(self.disk_percent, or_dash(self.disk_rate, short_rate),
                                   logic::heat(self.disk_percent, 60, None)),
            // Some laptops sit near 100 degrees all day by design, so this turns red late.
            Metric::System => Cell {
                top: degrees(self.system_temp),
                bottom: or_dash(self.cpu_watts, |v| format!("{v:.0} W")),
                mini: or_dash(self.system_temp, |v| format!("{v}°")),
                level: part(self.system_temp).clamp(0.0, 1.0),
                heat: logic::ramp(self.system_temp, 85, 110),
            },
            Metric::Network => Cell {
                top: format!("↓{}", or_dash(self.net_down, short_rate)),
                bottom: format!("↑{}", or_dash(self.net_up, short_rate)),
                mini: or_dash(self.net_down, short_rate),
                level: 0.0, // there is no "full" to compare a connection with
                heat: 0.0,
            },
            // The other way round: nearly empty is the trouble.
            Metric::Battery => loaded(self.battery_percent, if self.charging { "plugged".into() } else { "in use".into() },
                                      if self.charging { 0.0 } else { logic::ramp(self.battery_percent.map(|v| 100 - v), 75, 95) }),
        }
    }

    // What the graph draws: a share of 100, or a rate for the network.
    fn graphed(&self, metric: Metric) -> Option<f64> {
        match metric {
            Metric::Cpu => self.cpu_percent.map(f64::from),
            Metric::Gpu => self.gpu_percent.map(f64::from),
            Metric::Ram => self.ram_percent.map(f64::from),
            Metric::System => self.system_temp.map(f64::from),
            Metric::Network => self.net_down,
            Metric::Disk => self.disk_percent.map(f64::from),
            Metric::Battery => self.battery_percent.map(f64::from),
        }
    }

    // The number worth remembering the highest of: heat where there is any.
    fn notable(&self, metric: Metric) -> Option<f64> {
        if metric == Metric::Gpu { self.gpu_temp.map(f64::from).or(self.graphed(metric)) } else { self.graphed(metric) }
    }
}

pub const SAMPLES: usize = 30; // a minute, at one reading every two seconds
const QUIET_NETWORK: f64 = 100.0 * 1024.0; // a graph that is all hum should look flat

/// The last minute of every metric, and the highest each has been since Vitals started.
#[derive(Default)]
pub struct History {
    points: [[Option<f32>; SAMPLES]; METRICS],
    next: usize,
    peaks: [Option<f64>; METRICS],
    gpu_peak_is_heat: bool,
}

impl History {
    pub fn push(&mut self, reading: &Reading) {
        self.gpu_peak_is_heat |= reading.gpu_temp.is_some();
        for metric in Metric::ALL {
            let index = metric as usize;
            self.points[index][self.next] = reading.graphed(metric).map(|v| v as f32);
            // Once there is a temperature, a load must not be compared with it.
            let value = if metric == Metric::Gpu && self.gpu_peak_is_heat { reading.gpu_temp.map(f64::from) } else { reading.notable(metric) };
            if let Some(value) = value { self.peaks[index] = Some(self.peaks[index].map_or(value, |peak| peak.max(value))); }
        }
        self.next = (self.next + 1) % SAMPLES;
    }

    /// Nothing was read for a while, so the graph starts over. The highest values stay.
    pub fn forget_graph(&mut self) { self.points = Default::default(); }

    /// Heights from 0 to 1, oldest first; None where there was no reading.
    pub fn graph(&self, metric: Metric) -> [Option<f64>; SAMPLES] {
        let points = &self.points[metric as usize];
        let full = if metric == Metric::Network {
            points.iter().flatten().fold(QUIET_NETWORK, |most, &v| most.max(v as f64))
        } else {
            100.0
        };
        std::array::from_fn(|i| points[(self.next + i) % SAMPLES].map(|v| (v as f64 / full).clamp(0.0, 1.0)))
    }

    pub fn peak(&self, metric: Metric) -> Option<String> {
        let value = self.peaks[metric as usize]?;
        Some(match metric {
            Metric::Gpu if self.gpu_peak_is_heat => format!("{value:.0}°C"),
            Metric::System => format!("{value:.0}°C"),
            Metric::Network => format!("{}/s", short_rate(value)),
            _ => format!("{value:.0}%"),
        })
    }
}

const ALARM_READINGS: u32 = 15; // half a minute
const GPU_LIMIT: i32 = 86;
const COOLED_BY: i32 = 6;

/// Speaks up once when the graphics card has stayed too hot, and again only after it has cooled down. The
/// system temperature is no use here: some laptops call 100 degrees an ordinary day.
#[derive(Default)]
pub struct Alarm { hot_for: u32, told: bool }

impl Alarm {
    pub fn check(&mut self, reading: &Reading) -> Option<String> {
        let Some(temp) = reading.gpu_temp else { self.hot_for = 0; return None };
        if temp <= GPU_LIMIT - COOLED_BY { self.told = false; }
        self.hot_for = if temp >= GPU_LIMIT { self.hot_for + 1 } else { 0 };
        if self.hot_for < ALARM_READINGS || self.told { return None; }
        self.told = true;
        Some(format!("The graphics card has been hot for half a minute. It is {temp} °C now."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_sets() {
        assert_eq!(Metrics::parse("ram,cpu").serialize(), "cpu,ram", "always in the same order");
        assert_eq!(Metrics::parse("nonsense"), Metrics::default());
        assert_eq!(Metrics::parse(""), Metrics::default());
        for metric in Metric::ALL { assert_eq!(Metrics::parse(metric.key()), Metrics::of(&[metric])); }
        let one = Metrics::of(&[Metric::Cpu]);
        assert_eq!(one.toggled(Metric::Cpu), one, "the last one stays");
        assert_eq!(one.toggled(Metric::Disk).len(), 2);
    }

    #[test]
    fn rates_stay_short() {
        for (bytes, text) in [(0.0, "0K"), (1023.0 * 1024.0, "1.0M"), (950.0 * 1024.0, "950K"), (1.25 * 1048576.0, "1.2M"),
                              (34.0 * 1048576.0, "34M"), (2.5 * 1073741824.0, "2.5G")] {
            assert_eq!(short_rate(bytes), text);
        }
    }

    #[test]
    fn missing_readings_are_dashes() {
        for metric in Metric::ALL {
            let cell = Reading::default().cell(metric);
            assert!(cell.top.contains('—') && cell.mini == "—" && cell.level == 0.0 && cell.heat == 0.0, "{metric:?} {cell:?}");
        }
    }

    #[test]
    fn a_low_battery_is_the_hot_one() {
        let at = |percent, charging| Reading { battery_percent: Some(percent), charging, ..Reading::default() }.cell(Metric::Battery).heat;
        assert_eq!((at(80, false), at(5, false), at(5, true)), (0.0, 1.0, 0.0));
    }

    #[test]
    fn history_keeps_a_minute_and_the_peak() {
        let mut history = History::default();
        let cpu = |v| Reading { cpu_percent: Some(v), ..Reading::default() };
        history.push(&cpu(90));
        for _ in 0..SAMPLES { history.push(&cpu(10)); }
        assert!(history.graph(Metric::Cpu).iter().all(|p| p.is_some_and(|v| (v - 0.1).abs() < 0.001)), "the spike has scrolled off");
        assert_eq!(history.peak(Metric::Cpu).unwrap(), "90%", "but is remembered");
        history.push(&cpu(50));
        assert_eq!(history.graph(Metric::Cpu)[SAMPLES - 1], Some(0.5), "newest last");
        assert_eq!(history.graph(Metric::Gpu)[0], None);
        history.forget_graph();
        assert!(history.graph(Metric::Cpu).iter().all(Option::is_none) && history.peak(Metric::Cpu).is_some());
    }

    #[test]
    fn network_graph_scales_to_itself() {
        let mut history = History::default();
        let down = |v| Reading { net_down: Some(v), ..Reading::default() };
        history.push(&down(1024.0));
        assert!(history.graph(Metric::Network)[SAMPLES - 1].unwrap() < 0.02, "background hum stays flat");
        history.push(&down(10.0 * 1048576.0));
        assert_eq!(history.graph(Metric::Network)[SAMPLES - 1], Some(1.0));
        assert_eq!(history.peak(Metric::Network).unwrap(), "10M/s");
    }

    #[test]
    fn gpu_peak_never_mixes_load_and_heat() {
        let mut history = History::default();
        history.push(&Reading { gpu_percent: Some(99), gpu_temp: Some(60), ..Reading::default() });
        history.push(&Reading { gpu_percent: Some(99), ..Reading::default() });
        assert_eq!(history.peak(Metric::Gpu).unwrap(), "60°C");
    }

    #[test]
    fn the_alarm_waits_speaks_once_and_rearms() {
        let mut alarm = Alarm::default();
        let gpu = |t| Reading { gpu_temp: Some(t), ..Reading::default() };
        for _ in 1..ALARM_READINGS { assert_eq!(alarm.check(&gpu(90)), None); }
        assert_eq!(alarm.check(&gpu(80)), None, "a dip starts the count again");
        for _ in 1..ALARM_READINGS { assert_eq!(alarm.check(&gpu(90)), None); }
        assert!(alarm.check(&gpu(90)).unwrap().contains("graphics card"));
        for _ in 0..100 { assert_eq!(alarm.check(&gpu(90)), None, "once is enough"); }
        for _ in 0..100 { assert_eq!(alarm.check(&gpu(84)), None); }
        for _ in 0..100 { assert_eq!(alarm.check(&gpu(90)), None, "84 is not cooled down"); }
        alarm.check(&gpu(70));
        assert!((0..ALARM_READINGS).any(|_| alarm.check(&gpu(90)).is_some()), "hot again after cooling");
        assert_eq!(Alarm::default().check(&Reading::default()), None);
    }
}
