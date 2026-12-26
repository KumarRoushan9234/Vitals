//! The popup's contents: a minute of graphs, the biggest apps, and this PC's details and the settings folded
//! away until asked for. The same on every system; the window around it is not.
use crate::face::Face;
use crate::logic::{self, Rect, SortBy, Usage};
use crate::reading::{Metric, Metrics, SAMPLES};
use crate::sensors;
use crate::ui::{self, Canvas, Theme, ACCENT, HOT, WARM};
use crate::update;
use std::collections::HashMap;

pub const WIDTH: i32 = 340;
const ROW: i32 = 22;
pub const ACTION: i32 = 26;
const INFO_ROW: i32 = 16;
const ROWS: usize = 10;
const FEW_ROWS: i32 = 3; // rather no graphs than hardly any apps
const TOP: i32 = 38;
const HEADER: i32 = 24; // the line with the column names
const GRAPH: i32 = 46;
const GRAPH_GAP: i32 = 8;
const INSIDE: i32 = WIDTH - 24;
const EDGE: i32 = 328;
const CHIP: i32 = 38;
const COLUMNS: [(i32, &str, SortBy); 3] =
    [(214, "CPU", SortBy::Cpu), (282, "Memory", SortBy::Memory), (EDGE, "GPU", SortBy::Gpu)];
const END_WIDTH: i32 = 34;
const OPACITIES: [i32; 4] = [100, 85, 70, 50];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item { Pc, Settings, Show, Graphics, Opacity, Mini, Vertical, Lock, ClickThrough, Alert, Shortcut, Startup, Reset, TaskManager, Update, Quit }

const SETTINGS: [Item; 11] =
    [Item::Show, Item::Graphics, Item::Opacity, Item::Mini, Item::Vertical, Item::Lock, Item::ClickThrough, Item::Alert,
     Item::Shortcut, Item::Startup, Item::Reset];

impl Item {
    fn label(self) -> &'static str {
        match self {
            Item::Pc => "This PC",
            Item::Settings => "Settings",
            Item::Show => "Show",
            Item::Graphics => "Graphics card",
            Item::Opacity => "Opacity",
            Item::Mini => "Mini",
            Item::Vertical => "Vertical",
            Item::Lock => "Lock position",
            Item::ClickThrough => "Click-through",
            Item::Alert => "Warn when graphics stays hot",
            Item::Shortcut => "Hide and show with Ctrl+Alt+Shift+V",
            Item::Startup => ui::STARTUP_LABEL,
            Item::Reset => "Reset position",
            Item::TaskManager => ui::TASK_MANAGER_LABEL,
            Item::Update => match update::state() {
                update::State::Idle => "Check for updates",
                update::State::Checking => "Checking…",
                update::State::Current => "Up to date",
                update::State::Available(_) => "Update to",
                update::State::Installing => "Updating…",
                update::State::Ready => "Restarting…",
                update::State::Failed => "Update failed. Try again",
            },
            Item::Quit => "Quit Vitals",
        }
    }
}

/// What a click landed on.
#[derive(Clone, Debug, PartialEq)]
pub enum Hit { Nothing, Redraw, Item(Item), Opacity(i32), Show(Metric), End(String) }

/// What the system told us when the popup opened.
#[derive(Default)]
pub struct Facts {
    pub info: Vec<(&'static str, String)>,
    pub available: Metrics,
    pub gpus: Vec<String>,
    pub shortcut: bool,
    pub task_manager: bool,
    pub self_update: bool, // false where only the download page can be offered
}

pub struct Popup {
    pub menu: Vec<(Item, i32)>, // row and its logical top
    pub open: Option<Item>,     // the unfolded section, if any
    pub above: bool,            // the popup sits above the widget, so it grows upwards
    pub samples: Vec<Usage>,
    pub startup: bool,
    pub asking: Option<String>, // the app whose row asks whether to end it; the list holds still meanwhile
    facts: Facts,
    rows: usize,                // how many apps fit on this screen
    graph_rows: i32,
    names: HashMap<String, (String, bool)>, // what an app calls itself, and whether it may be ended
    sort: SortBy,
    hover: Option<Item>,
    hover_row: Option<usize>,
}

impl Popup {
    pub fn new(facts: Facts, startup: bool) -> Popup {
        update::forget();
        Popup {
            menu: Vec::new(), open: None, above: true, samples: Vec::new(), startup, asking: None, facts, rows: ROWS,
            graph_rows: 0, names: HashMap::new(), sort: SortBy::Memory, hover: None, hover_row: None,
        }
    }

    #[cfg(test)]
    #[allow(dead_code)] // the window tests are not published
    pub fn available_for_tests(&mut self, metrics: Metrics) { self.facts.available = metrics; }

    fn offers(&self, item: Item) -> bool {
        match item {
            Item::Graphics => self.facts.gpus.len() > 1,
            Item::Shortcut => self.facts.shortcut,
            Item::TaskManager => self.facts.task_manager,
            _ => true,
        }
    }

    /// Places everything for whichever section is unfolded, listing as many apps as then still fit in `room`.
    /// Returns the logical height.
    pub fn arrange(&mut self, face: &Face, room: i32) -> i32 {
        self.menu.clear();
        let mut y = 0;
        let mut rows = vec![Item::Pc, Item::Settings];
        if self.open == Some(Item::Settings) { rows.extend(SETTINGS); }
        rows.extend([Item::TaskManager, Item::Update, Item::Quit]);
        for item in rows {
            if !self.offers(item) { continue; }
            self.menu.push((item, y));
            y += ACTION;
            // One extra row for uptime.
            if item == Item::Pc && self.open == Some(Item::Pc) { y += (self.facts.info.len() as i32 + 1) * INFO_ROW + 6; }
        }
        y += 6;
        self.graph_rows = graph_grid(face.settings.show).1;
        let fit = |graphs: i32| logic::app_rows(room, TOP + graphs * GRAPH + HEADER + 10 + y, ROW, ROWS as i32);
        if fit(self.graph_rows) < FEW_ROWS { self.graph_rows = 0; }
        self.rows = fit(self.graph_rows) as usize;
        let top = self.menu_top();
        for (_, row) in &mut self.menu { *row += top; }
        top + y
    }

    fn header_top(&self) -> i32 { TOP + self.graph_rows * GRAPH }
    pub fn list_top(&self) -> i32 { self.header_top() + HEADER }
    fn menu_top(&self) -> i32 { self.list_top() + self.rows as i32 * ROW + 10 }

    fn item_at(&self, y: i32) -> Option<Item> {
        self.menu.iter().find(|&&(_, top)| (top..top + ACTION).contains(&y)).map(|&(item, _)| item)
    }

    fn row_at(&self, y: i32) -> Option<usize> {
        let row = usize::try_from((y - self.list_top()).div_euclid(ROW)).ok()?;
        (row < self.rows).then_some(row)
    }

    fn biggest(&self) -> Vec<Usage> { logic::top(&self.samples, self.sort, self.rows) }

    fn name(&mut self, usage: &Usage) -> (String, bool) {
        self.names.entry(usage.name.clone()).or_insert_with(|| (sensors::describe(usage), sensors::can_end(usage))).clone()
    }

    /// The pointer moved to these pixels, or left. Returns whether anything looks different.
    pub fn point_at(&mut self, theme: &Theme, y: Option<i32>) -> bool {
        let y = y.map(|y| (y as f64 / theme.scale) as i32);
        let next = (y.and_then(|y| self.item_at(y)), y.and_then(|y| self.row_at(y)));
        let changed = next != (self.hover, self.hover_row);
        (self.hover, self.hover_row) = next;
        changed
    }

    /// A click at these pixels. Sorting and the question about ending an app are settled here.
    pub fn hit(&mut self, theme: &Theme, px: i32, py: i32) -> Hit {
        let (x, y) = ((px as f64 / theme.scale) as i32, (py as f64 / theme.scale) as i32);
        if (self.header_top()..self.list_top()).contains(&y) && self.asking.is_none() {
            if x > COLUMNS[0].0 - 56 { self.sort = COLUMNS.iter().find(|c| x <= c.0).map_or(SortBy::Gpu, |c| c.2); }
            return Hit::Redraw;
        }
        if let Some(row) = self.row_at(y) {
            let Some(usage) = self.biggest().into_iter().nth(row) else { return Hit::Nothing };
            let on_end = x > EDGE - END_WIDTH;
            if let Some(name) = self.asking.take() {
                return if on_end && name == usage.name { Hit::End(name) } else { Hit::Redraw };
            }
            if on_end && self.name(&usage).1 { self.asking = Some(usage.name); }
            return Hit::Redraw;
        }
        if self.asking.take().is_some() { return Hit::Redraw; }
        let Some(item) = self.item_at(y) else { return Hit::Nothing };
        match item {
            Item::Opacity => chip_at(x, OPACITIES.len()).map_or(Hit::Nothing, |i| Hit::Opacity(OPACITIES[i])),
            Item::Show => {
                let offered: Vec<Metric> = self.facts.available.iter().collect();
                chip_at(x, offered.len()).map_or(Hit::Nothing, |i| Hit::Show(offered[i]))
            }
            item => Hit::Item(item),
        }
    }

    /// The card after the one in use, going round.
    pub fn next_gpu(&self, current: Option<&str>) -> Option<String> {
        let gpus = &self.facts.gpus;
        let at = gpus.iter().position(|g| Some(g.as_str()) == current).unwrap_or(0);
        gpus.get((at + 1) % gpus.len().max(1)).cloned()
    }

    pub fn unfold(&mut self, section: Item) {
        self.open = if self.open == Some(section) { None } else { Some(section) };
    }

    pub fn draw(&mut self, face: &Face, canvas: &Canvas) {
        let t = &face.theme;
        let pen = Pen { canvas, t };
        let settings = &face.settings;
        canvas.fill(pen.rect(0, 0, WIDTH, 2000), t.back);
        pen.left("Vitals", t.strong, t.text, 12, 12);
        if let (Some(used), Some(total)) = (face.reading.gpu_memory_used_mb, face.reading.gpu_memory_total_mb) {
            let text = format!("Video memory {:.1} / {:.1} GB", used as f64 / 1024.0, total as f64 / 1024.0);
            pen.right(&text, t.small, t.dim, EDGE, 13);
        }
        pen.line(TOP - 4);
        if self.graph_rows > 0 { draw_graphs(&pen, face); }

        let header = self.header_top() + 3;
        if self.asking.is_some() { pen.left("Unsaved work will be lost", t.small, WARM, 12, header); }
        else { pen.left("Top apps", t.small, t.dim, 12, header); }
        for (edge, name, by) in COLUMNS {
            if self.asking.is_none() { pen.right(name, t.small, if by == self.sort { ACCENT } else { t.dim }, edge, header); }
        }
        for (i, usage) in self.biggest().iter().enumerate() {
            let y = self.list_top() + i as i32 * ROW;
            let (mut name, may_end) = self.name(usage);
            if self.asking.as_ref() == Some(&usage.name) {
                canvas.fill(pen.rect(4, y - 2, WIDTH - 8, ROW), t.hover);
                canvas.text(&format!("End {name}?"), t.strong, t.text, pen.rect(12, y, 220, ROW), ui::ELLIPSIS);
                pen.right("Keep", t.body, t.dim, COLUMNS[1].0, y);
                pen.right("End", t.strong, HOT, EDGE, y);
                continue;
            }
            if usage.count > 1 { name += &format!(" ({})", usage.count); }
            canvas.text(&name, t.body, t.text, pen.rect(12, y, 160, ROW), ui::ELLIPSIS);
            pen.right(&format!("{:.1}%", usage.cpu), t.body, t.text, COLUMNS[0].0, y);
            let mb = usage.memory as f64 / (1u64 << 20) as f64;
            let memory = if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") };
            pen.right(&memory, t.body, t.text, COLUMNS[1].0, y);
            if self.hover_row == Some(i) && may_end { pen.right("End", t.body, HOT, EDGE, y); }
            else { pen.right(&format!("{:.0}%", usage.gpu), t.body, t.text, EDGE, y); }
        }

        pen.line(self.menu_top() - 5);
        for &(item, y) in &self.menu {
            if self.hover == Some(item) { canvas.fill(pen.rect(4, y, WIDTH - 8, ACTION), t.hover); }
            let news = match (item, update::state()) { (Item::Update, update::State::Available(version)) => Some(version), _ => None };
            let (color, left) = (if news.is_some() { ACCENT } else { t.text }, if SETTINGS.contains(&item) { 24 } else { 12 });
            match &news {
                Some(version) => pen.left(&format!("{} {version}", item.label()), t.strong, color, left, y + 5),
                None => pen.left(item.label(), t.body, color, left, y + 5),
            }
            if matches!(item, Item::Pc | Item::Settings) {
                pen.right(if self.open == Some(item) { "▾" } else { "▸" }, t.body, t.dim, EDGE, y + 5);
            }
            match item {
                Item::TaskManager => pen.right("↗", t.body, t.dim, EDGE, y + 5),
                Item::Update if news.is_none() => pen.right(update::VERSION, t.body, t.dim, EDGE, y + 5),
                Item::Update if !self.facts.self_update => pen.right("↗", t.body, t.dim, EDGE, y + 5),
                Item::Opacity => pen.chips(y, OPACITIES.iter().map(|&p| (format!("{p}%"), settings.opacity == p)).collect()),
                Item::Show => pen.chips(y, self.facts.available.iter().map(|m| (m.label().into(), settings.show.has(m))).collect()),
                Item::Graphics => {
                    let name = settings.gpu.as_ref().filter(|g| self.facts.gpus.contains(g)).or(self.facts.gpus.first());
                    let area = pen.rect(EDGE - 200, y + 5, 200, 18);
                    canvas.text(name.map_or("", String::as_str), t.body, t.dim, area, ui::RIGHT | ui::ELLIPSIS);
                }
                _ => {}
            }
            let on = match item {
                Item::Mini => settings.mini,
                Item::Vertical => settings.vertical,
                Item::Lock => settings.pinned.is_some(),
                Item::ClickThrough => settings.click_through,
                Item::Alert => settings.alert,
                Item::Shortcut => settings.shortcut,
                Item::Startup => self.startup,
                _ => false,
            };
            if on { pen.right("✓", t.strong, ACCENT, EDGE, y + 5); }
            if item == Item::Pc && self.open == Some(Item::Pc) {
                let uptime = ("Running for", sensors::uptime());
                for (i, (label, value)) in self.facts.info.iter().chain(Some(&uptime)).enumerate() {
                    let y = y + ACTION + i as i32 * INFO_ROW;
                    pen.left(label, t.small, t.dim, 24, y);
                    canvas.text(value, t.small, t.text, pen.rect(100, y, EDGE - 100, INFO_ROW), ui::RIGHT | ui::ELLIPSIS);
                }
            }
        }
    }
}

// Chips line up from the right edge; this is the one under a logical x.
fn chip_at(x: i32, count: usize) -> Option<usize> {
    let index = usize::try_from((x - (EDGE - count as i32 * CHIP)).div_euclid(CHIP)).ok()?;
    (index < count).then_some(index)
}

// A minute of battery is a flat line, so it gets no graph. Returns the graphs, and the rows and columns they need.
fn graph_grid(show: Metrics) -> (Vec<Metric>, i32, i32) {
    let graphs: Vec<Metric> = show.iter().filter(|&m| m != Metric::Battery).collect();
    let count = graphs.len() as i32;
    let columns = match count { 4 => 2, n => n.clamp(1, 3) };
    (graphs, (count + columns - 1) / columns, columns)
}

fn draw_graphs(pen: &Pen, face: &Face) {
    let t = pen.t;
    let (graphs, _, columns) = graph_grid(face.settings.show);
    let width = (INSIDE - (columns - 1) * GRAPH_GAP) / columns;
    for (i, metric) in graphs.into_iter().enumerate() {
        let x = 12 + (i as i32 % columns) * (width + GRAPH_GAP);
        let y = TOP + (i as i32 / columns) * GRAPH;
        pen.left(metric.label(), t.small, t.dim, x, y);
        if let Some(peak) = face.history.peak(metric) { pen.right(&format!("max {peak}"), t.small, t.dim, x + width, y); }
        let area = pen.rect(x, y + 16, width, GRAPH - 22);
        pen.canvas.fill(area, t.hover);
        let edge = |i: usize| area.x + area.w * i as i32 / SAMPLES as i32;
        for (i, point) in face.history.graph(metric).into_iter().enumerate() {
            let Some(level) = point else { continue };
            let cap = t.px(2);
            let height = ((area.h - cap) as f64 * level).round() as i32 + cap;
            let column = Rect::new(edge(i), area.bottom() - height, edge(i + 1) - edge(i), height);
            pen.canvas.fill(column, logic::mix(t.hover, ACCENT, 0.35));
            pen.canvas.fill(Rect { h: cap, ..column }, ACCENT);
        }
    }
}

struct Pen<'a> { canvas: &'a Canvas, t: &'a Theme }

impl Pen<'_> {
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> Rect {
        let t = self.t;
        Rect::new(t.px(x), t.px(y), t.px(w), t.px(h))
    }

    fn line(&self, y: i32) { self.canvas.fill(Rect::new(self.t.px(8), self.t.px(y), self.t.px(WIDTH - 16), 1), self.t.line); }

    fn left(&self, text: &str, font: ui::Font, color: logic::Rgb, x: i32, y: i32) {
        self.canvas.text(text, font, color, self.rect(x, y, 260, 18), 0);
    }

    fn right(&self, text: &str, font: ui::Font, color: logic::Rgb, edge: i32, y: i32) {
        self.canvas.text(text, font, color, self.rect(edge - 200, y, 200, 18), ui::RIGHT);
    }

    fn chips(&self, y: i32, chips: Vec<(String, bool)>) {
        let left = EDGE - chips.len() as i32 * CHIP;
        for (i, (text, chosen)) in chips.iter().enumerate() {
            let (font, color) = if *chosen { (self.t.strong, ACCENT) } else { (self.t.body, self.t.dim) };
            self.right(text, font, color, left + (i as i32 + 1) * CHIP, y + 5);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_line_up_from_the_right() {
        assert_eq!(chip_at(EDGE - 1, 4), Some(3));
        assert_eq!(chip_at(EDGE - 4 * CHIP, 4), Some(0));
        assert_eq!(chip_at(EDGE - 4 * CHIP - 1, 4), None);
        assert_eq!(chip_at(EDGE, 4), None);
        assert!(EDGE - Metric::ALL.len() as i32 * CHIP > 24 + 30, "every metric fits beside the word Show");
    }

    #[test]
    fn graphs_fill_their_rows() {
        for (show, rows, columns) in [("cpu", 1, 1), ("cpu,gpu,ram", 1, 3), ("cpu,gpu,ram,system", 2, 2),
                                      ("cpu,gpu,ram,system,network,disk,battery", 2, 3), ("battery", 0, 1)] {
            let (_, r, c) = graph_grid(Metrics::parse(show));
            assert_eq!((r, c), (rows, columns), "{show}");
        }
    }

    #[test]
    fn cards_take_turns() {
        let popup = Popup::new(Facts { gpus: vec!["A".into(), "B".into()], ..Facts::default() }, false);
        assert_eq!(popup.next_gpu(None).as_deref(), Some("B"), "the first is what None means");
        assert_eq!(popup.next_gpu(Some("B")).as_deref(), Some("A"));
        assert_eq!(popup.next_gpu(Some("gone")).as_deref(), Some("B"));
    }
}
