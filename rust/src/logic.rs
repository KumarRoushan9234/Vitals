//! Everything that needs no operating system: settings, placement, heat and ranking.
use crate::reading::Metrics;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point { pub x: i32, pub y: i32 }

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Rect { Rect { x, y, w, h } }
    pub fn right(&self) -> i32 { self.x + self.w }
    pub fn bottom(&self) -> i32 { self.y + self.h }
    pub fn point(&self) -> Point { Point { x: self.x, y: self.y } }
    pub fn contains(&self, x: i32, y: i32) -> bool { x >= self.x && x < self.right() && y >= self.y && y < self.bottom() }
    pub fn covers(&self, other: &Rect) -> bool {
        self.x <= other.x && self.y <= other.y && self.right() >= other.right() && self.bottom() >= other.bottom()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub free: Option<Point>,   // where the user dragged it; None means the bottom right corner
    pub pinned: Option<Point>, // set while the position is locked; it then cannot be dragged
    pub click_through: bool,
    pub vertical: bool,
    pub mini: bool,
    pub startup: bool,         // start with the computer, unless turned off
    pub opacity: i32,
    pub show: Metrics,
    pub alert: bool,           // say so when the graphics card stays too hot
    pub shortcut: bool,        // a key combination that shows and hides it
    pub gpu: Option<String>,   // the chosen graphics card; None means the one with the most memory
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { free: None, pinned: None, click_through: false, vertical: false, mini: false, startup: true, opacity: 100,
                   show: Metrics::default(), alert: false, shortcut: false, gpu: None }
    }
}

impl Settings {
    // The same file format as the C# version, so the two can share it.
    pub fn parse(text: &str) -> Settings {
        let mut settings = Settings::default();
        for line in text.lines() {
            let Some((name, value)) = line.trim().split_once('=') else { continue };
            match name {
                "clickThrough" => settings.click_through = value == "1",
                "vertical" => settings.vertical = value == "1",
                "mini" => settings.mini = value == "1",
                "startup" => settings.startup = value != "0",
                // Never below 30: an invisible widget could not be found again.
                "opacity" => if let Ok(percent) = value.parse::<i32>() { settings.opacity = percent.clamp(30, 100) },
                "show" => settings.show = Metrics::parse(value),
                "alert" => settings.alert = value == "1",
                "shortcut" => settings.shortcut = value == "1",
                "gpu" => settings.gpu = (!value.is_empty()).then(|| value.to_string()),
                "free" => settings.free = parse_point(value),
                "pinned" => settings.pinned = parse_point(value),
                _ => {}
            }
        }
        settings
    }

    pub fn serialize(&self) -> String {
        let mut text = String::new();
        for (name, point) in [("free", self.free), ("pinned", self.pinned)] {
            if let Some(p) = point { text += &format!("{name}={},{}\n", p.x, p.y) }
        }
        if let Some(gpu) = &self.gpu { text += &format!("gpu={gpu}\n"); }
        text + &format!("clickThrough={}\nmini={}\nstartup={}\nvertical={}\nopacity={}\nshow={}\nalert={}\nshortcut={}\n",
                        self.click_through as u8, self.mini as u8, self.startup as u8, self.vertical as u8, self.opacity,
                        self.show.serialize(), self.alert as u8, self.shortcut as u8)
    }
}

fn parse_point(value: &str) -> Option<Point> {
    let (x, y) = value.split_once(',')?;
    Some(Point { x: x.parse().ok()?, y: y.parse().ok()? })
}

// The screen minus the taskbar, on whichever edge it sits. An auto-hidden one leaves only a sliver, so at
// least half of it has to be on screen to count.
pub fn room(screen: Rect, taskbar: Rect, fullscreen: bool) -> Rect {
    let width = taskbar.right().min(screen.right()) - taskbar.x.max(screen.x);
    let height = taskbar.bottom().min(screen.bottom()) - taskbar.y.max(screen.y);
    let flat = taskbar.w > taskbar.h;
    let shown = if flat { height > 0 && height >= taskbar.h / 2 } else { width > 0 && width >= taskbar.w / 2 };
    if fullscreen || !shown { return screen; }
    let mut room = screen;
    if flat {
        if taskbar.y + taskbar.h / 2 < screen.y + screen.h / 2 {
            room.y = taskbar.bottom();
            room.h = screen.bottom() - room.y;
        } else {
            room.h = taskbar.y - screen.y;
        }
    } else if taskbar.x + taskbar.w / 2 < screen.x + screen.w / 2 {
        room.x = taskbar.right();
        room.w = screen.right() - room.x;
    } else {
        room.w = taskbar.x - screen.x;
    }
    room
}

/// Writes the whole file beside the old one and swaps them, so a crash part way cannot lose the settings.
pub fn save(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let fresh = path.with_extension("new");
    let mut file = std::fs::File::create(&fresh)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&fresh, path)
}

/// `screen` is the one the widget belongs on, and `taskbar` the one on that screen.
pub fn choose(settings: &Settings, screen: Rect, taskbar: Rect, fullscreen: bool, w: i32, h: i32, gap: i32) -> Point {
    // Always keep a gap from the taskbar, and from the bottom edge that reveals a hidden one.
    let room = room(screen, taskbar, fullscreen);
    let corner = Point { x: room.right() - w - gap, y: room.bottom() - h - gap };
    let Some(chosen) = settings.pinned.or(settings.free) else { return corner };
    let mut point = keep(chosen, w, h, screen);
    if room.x > screen.x { point.x = point.x.max(room.x + gap); }
    if room.right() < screen.right() { point.x = point.x.min(corner.x); }
    if room.y > screen.y { point.y = point.y.max(room.y + gap); }
    point.y = point.y.min(corner.y);
    point
}

/// How many app rows fit once everything else in the panel has its room.
pub fn app_rows(room: i32, others: i32, row: i32, most: i32) -> i32 { ((room - others) / row).clamp(0, most) }

/// The panel's top after a section opens or closes: above the widget it grows upwards, and it stays on screen.
pub fn unfold_top(above: bool, before: Rect, height: i32, area: Rect) -> i32 {
    let top = if above { before.bottom() - height } else { before.y };
    top.min(area.bottom() - height).max(area.y)
}

// Where a widget goes when it changes size: the edges nearest the screen border stay put.
pub fn resize(old: Rect, w: i32, h: i32, screen: Rect) -> Point {
    let right = old.x + old.w / 2 > screen.x + screen.w / 2;
    let bottom = old.y + old.h / 2 > screen.y + screen.h / 2;
    Point { x: if right { old.right() - w } else { old.x }, y: if bottom { old.bottom() - h } else { old.y } }
}

fn keep(point: Point, w: i32, h: i32, area: Rect) -> Point {
    Point { x: point.x.min(area.right() - w).max(area.x), y: point.y.min(area.bottom() - h).max(area.y) }
}

pub const PULSE_FROM: f64 = 0.9;

pub fn ramp(value: Option<i32>, from: i32, to: i32) -> f64 {
    value.map_or(0.0, |v| ((v - from) as f64 / (to - from) as f64).clamp(0.0, 1.0))
}

// 0 is calm, 1 is as hot as it gets. Whichever of load and temperature is worse wins.
pub fn heat(load: Option<i32>, calm_load: i32, temp: Option<i32>) -> f64 {
    ramp(load, calm_load, 95).max(ramp(temp, 60, 90))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

pub const ACCENT: Rgb = Rgb(32, 178, 140);
pub const WARM: Rgb = Rgb(214, 140, 20);
pub const HOT: Rgb = Rgb(232, 72, 72);

pub struct Palette {
    pub back: Rgb,
    pub text: Rgb,
    pub dim: Rgb,
    pub hover: Rgb,
    pub line: Rgb,
    pub heat_back: Rgb, // what a cell turns into at full heat
    pub hot_text: Rgb,
}

impl Palette {
    pub fn new(light: bool) -> Palette {
        let pick = |l: Rgb, d: Rgb| if light { l } else { d };
        let gray = |v: u8| Rgb(v, v, v);
        Palette {
            back: pick(gray(246), gray(32)),
            text: pick(gray(20), gray(240)),
            dim: pick(gray(105), gray(150)),
            hover: pick(gray(230), gray(52)),
            line: pick(gray(220), gray(58)),
            heat_back: pick(Rgb(240, 140, 130), Rgb(128, 22, 22)),
            hot_text: pick(Rgb(70, 0, 0), Rgb(255, 222, 210)),
        }
    }
}

pub fn mix(from: Rgb, to: Rgb, amount: f64) -> Rgb {
    let t = amount.clamp(0.0, 1.0);
    let one = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t).round() as u8;
    Rgb(one(from.0, to.0), one(from.1, to.1), one(from.2, to.2))
}

// Ease-out position between two values; progress runs from 0 to 1.
pub fn glide(from: f64, to: f64, progress: f64) -> f64 {
    let left = 1.0 - progress.clamp(0.0, 1.0);
    to + (from - to) * left * left * left
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SortBy { Cpu, Memory, Gpu }

#[derive(Clone, Debug)]
pub struct Usage {
    pub name: String,
    pub pid: u32,   // one process of the group, used to look up its description
    pub count: u32,
    pub cpu: f64,   // percent of all cores
    pub memory: i64, // private working set, as Task Manager shows it
    pub gpu: f64,   // percent of the busiest engine
}

// Groups the processes of one app together (like Task Manager) and returns the biggest.
pub fn top(processes: &[Usage], by: SortBy, count: usize) -> Vec<Usage> {
    let mut groups: std::collections::HashMap<String, Usage> = std::collections::HashMap::new();
    for process in processes {
        groups.entry(process.name.to_lowercase())
            .and_modify(|group| {
                group.count += 1;
                group.cpu += process.cpu;
                group.memory += process.memory;
                group.gpu = (group.gpu + process.gpu).min(100.0);
            })
            .or_insert_with(|| process.clone());
    }
    let mut sorted: Vec<Usage> = groups.into_values().collect();
    let value = |u: &Usage| match by { SortBy::Cpu => u.cpu, SortBy::Gpu => u.gpu, SortBy::Memory => u.memory as f64 };
    sorted.sort_by(|a, b| value(b).total_cmp(&value(a)).then(b.memory.cmp(&a.memory)));
    sorted.truncate(count);
    sorted
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::new(0, 0, 1920, 1080);
    const SHOWN: Rect = Rect::new(0, 1032, 1920, 48);
    const HIDDEN: Rect = Rect::new(0, 1078, 1920, 48);

    fn at(settings: Settings, taskbar: Rect, fullscreen: bool) -> (i32, i32) {
        let p = choose(&settings, SCREEN, taskbar, fullscreen, 210, 36, 10);
        (p.x, p.y)
    }

    fn free(x: i32, y: i32) -> Settings { Settings { free: Some(Point { x, y }), ..Settings::default() } }

    #[test]
    fn placement() {
        assert_eq!(at(Settings::default(), SHOWN, false), (1700, 986), "above a shown taskbar with a gap");
        assert_eq!(at(Settings::default(), HIDDEN, false), (1700, 1034));
        assert_eq!(at(Settings::default(), SHOWN, true), (1700, 1034));
        assert_eq!(at(Settings::default(), Rect::default(), false), (1700, 1034));
        assert_eq!(at(free(9000, -500), SHOWN, false), (1710, 0), "pulled back on screen");
        assert_eq!(at(free(300, 1070), SHOWN, false), (300, 986));
        assert_eq!(at(free(300, 1070), HIDDEN, false), (300, 1034));
        assert_eq!(at(free(500, 200), SHOWN, false), (500, 200));
        let locked = || Settings { pinned: Some(Point { x: 1700, y: 1044 }), ..free(1, 1) };
        assert_eq!(at(locked(), HIDDEN, false), (1700, 1034), "locked still keeps the gap");
        assert_eq!(at(locked(), SHOWN, false), (1700, 986), "locked steps above a shown taskbar");
        let high = Settings { pinned: Some(Point { x: 500, y: 200 }), ..free(1, 1) };
        assert_eq!(at(high, SHOWN, false), (500, 200), "locked stays where it was put");

        let top = Rect::new(0, 0, 1920, 48);
        assert_eq!(at(Settings::default(), top, false), (1700, 1034), "a taskbar on top leaves the corner alone");
        assert_eq!(at(free(300, 0), top, false), (300, 58), "and pushes the widget below it");
        let right = Rect::new(1872, 0, 48, 1080);
        assert_eq!(at(Settings::default(), right, false), (1652, 1034), "left of a taskbar on the right");
        assert_eq!(at(free(1900, 500), right, false), (1652, 500));
        assert_eq!(at(free(0, 500), Rect::new(0, 0, 48, 1080), false), (58, 500), "right of a taskbar on the left");
        assert_eq!(at(Settings::default(), Rect::new(1918, 0, 48, 1080), false), (1700, 1034), "a hidden side bar");
    }

    #[test]
    fn each_screen_has_its_own_taskbar() {
        let left = Rect::new(-2560, -200, 2560, 1440);
        let bar = Rect::new(-2560, 1192, 2560, 48);
        let at = |settings: Settings, bar| { let p = choose(&settings, left, bar, false, 210, 36, 10); (p.x, p.y) };
        assert_eq!(at(free(-300, 1230), bar), (-300, 1146), "above the taskbar of a second screen");
        assert_eq!(at(free(-300, 1230), Rect::default()), (-300, 1194), "a second screen without one");
        assert_eq!(at(free(-100, 500), bar), (-210, 500), "not cut in half between two screens");
        assert_eq!(at(Settings::default(), bar), (-220, 1146));
    }

    #[test]
    fn settings_are_swapped_in_whole() {
        let path = std::env::temp_dir().join(format!("vitals-save-{}.txt", std::process::id()));
        save(&path, "first").unwrap();
        save(&path, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        assert!(!path.with_extension("new").exists(), "nothing left behind");
        std::fs::remove_file(&path).unwrap();
        assert!(save(&std::env::temp_dir().join("no-such-folder/x.txt"), "x").is_err());
    }

    #[test]
    fn unfolding_stays_on_screen() {
        let area = Rect::new(0, 0, 1920, 1000);
        assert_eq!(unfold_top(true, Rect::new(0, 500, 340, 400), 500, area), 400, "above: grows upwards");
        assert_eq!(unfold_top(true, Rect::new(0, 100, 340, 400), 900, area), 0);
        assert_eq!(unfold_top(false, Rect::new(0, 200, 340, 400), 600, area), 200, "below: grows downwards");
        assert_eq!(unfold_top(false, Rect::new(0, 600, 340, 400), 900, area), 100, "but not off the bottom");
    }

    #[test]
    fn short_screens_show_fewer_apps() {
        assert_eq!(app_rows(1040, 370, 22, 10), 10);
        assert_eq!(app_rows(520, 370, 22, 10), 6);
        assert_eq!(app_rows(300, 370, 22, 10), 0);
    }

    #[test]
    fn size_change_keeps_the_nearest_corner() {
        assert_eq!(resize(Rect::new(1700, 986, 210, 36), 78, 20, SCREEN), Point { x: 1832, y: 1002 });
        assert_eq!(resize(Rect::new(10, 10, 210, 36), 78, 20, SCREEN), Point { x: 10, y: 10 });
    }

    #[test]
    fn settings_file() {
        let full = Settings { free: Some(Point { x: -3, y: 4 }), pinned: Some(Point { x: 5, y: 6 }),
                              click_through: true, vertical: true, mini: true, startup: false, opacity: 70,
                              show: Metrics::parse("cpu,battery"), alert: true, shortcut: true,
                              gpu: Some("AMD Radeon 610M".into()) };
        assert_eq!(Settings::parse(&full.serialize()), full);
        assert_eq!(Settings::parse("free=1\nclickThrough=yes\n=\nfree=99999999999,1\nhello"), Settings::default());
        assert_eq!(Settings::parse("opacity=0").opacity, 30);
        assert_eq!(Settings::parse("opacity=500").opacity, 100);
        assert!(Settings::parse("opacity=70\r\nmini=1\r\n").mini, "Windows line ends");
    }

    #[test]
    fn heat_colors_and_glide() {
        assert_eq!(heat(Some(10), 50, Some(40)), 0.0);
        assert_eq!(heat(None, 50, None), 0.0);
        assert_eq!(heat(Some(95), 50, Some(40)), 1.0);
        assert_eq!(heat(Some(5), 50, Some(75)), 0.5);
        assert_eq!(mix(Rgb(0, 0, 0), Rgb(255, 255, 255), 0.5), Rgb(128, 128, 128));
        assert_eq!(mix(Rgb(0, 0, 0), Rgb(255, 255, 255), 7.0), Rgb(255, 255, 255));
        assert_eq!(glide(2.0, 8.0, 0.0), 2.0);
        assert_eq!(glide(2.0, 8.0, 1.0), 8.0);
        assert!(glide(2.0, 8.0, 0.5) > 5.0);
    }

    #[test]
    fn ranking_groups_apps() {
        let one = |name: &str, memory, cpu| Usage { name: name.into(), pid: 1, count: 1, cpu, memory, gpu: 0.0 };
        let list = [one("brave", 100, 1.0), one("Brave", 300, 2.0), one("node", 200, 9.0), one("idle", 1, 0.0)];
        let by_memory = top(&list, SortBy::Memory, 2);
        assert_eq!((by_memory.len(), by_memory[0].name.as_str(), by_memory[0].memory, by_memory[0].count), (2, "brave", 400, 2));
        assert_eq!(top(&list, SortBy::Cpu, 1)[0].name, "node");
    }
}
