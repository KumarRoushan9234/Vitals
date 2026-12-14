//! Everything that needs no Windows: settings, placement, heat and ranking.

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

#[derive(Debug, PartialEq)]
pub struct Settings {
    pub free: Option<Point>,   // where the user dragged it; None means the bottom right corner
    pub pinned: Option<Point>, // set while the position is locked; it then cannot be dragged
    pub click_through: bool,
    pub vertical: bool,
    pub mini: bool,
    pub startup: bool,         // start with Windows, unless turned off
    pub opacity: i32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { free: None, pinned: None, click_through: false, vertical: false, mini: false, startup: true, opacity: 100 }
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
        text + &format!("clickThrough={}\nmini={}\nstartup={}\nvertical={}\nopacity={}\n", self.click_through as u8,
                        self.mini as u8, self.startup as u8, self.vertical as u8, self.opacity)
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

pub fn choose(settings: &Settings, all: Rect, screen: Rect, taskbar: Rect, fullscreen: bool,
              w: i32, h: i32, gap: i32) -> Point {
    // Always keep a gap from the taskbar, and from the bottom edge that reveals a hidden one.
    let room = room(screen, taskbar, fullscreen);
    let corner = Point { x: room.right() - w - gap, y: room.bottom() - h - gap };
    let Some(chosen) = settings.pinned.or(settings.free) else { return corner };
    let mut point = keep(chosen, w, h, all);
    let on_screen = point.x < screen.right() && point.x + w > screen.x
        && point.y < screen.bottom() && point.y + h > screen.y;
    if on_screen {
        if room.x > screen.x { point.x = point.x.max(room.x + gap); }
        if room.right() < screen.right() { point.x = point.x.min(corner.x); }
        if room.y > screen.y { point.y = point.y.max(room.y + gap); }
        point.y = point.y.min(corner.y);
    }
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
        let p = choose(&settings, SCREEN, SCREEN, taskbar, fullscreen, 210, 36, 10);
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
                              click_through: true, vertical: true, mini: true, startup: false, opacity: 70 };
        assert_eq!(Settings::parse(&full.serialize()), full);
        assert_eq!(Settings::parse("free=1\nclickThrough=yes\n=\nfree=99999999999,1\nhello"), Settings::default());
        assert_eq!(Settings::parse("opacity=0").opacity, 30);
        assert_eq!(Settings::parse("opacity=500").opacity, 100);
        assert_eq!(Settings::parse("opacity=70\r\nmini=1\r\n").mini, true, "Windows line ends");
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
