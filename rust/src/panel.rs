//! The popup: the ten biggest apps, plus this PC's details and the settings folded away until asked for.
use crate::logic::{self, Rect, SortBy, Usage};
use crate::sensors::{self, Processes};
use crate::ui::{self, Canvas, Theme, ACCENT};
use crate::widget::{self, with, App};
use crate::win::*;
use std::collections::HashMap;
use std::ptr::null;

const CLASS: &str = "VitalsPanel";
const WIDTH: i32 = 340;
const ROW: i32 = 22;
const ACTION: i32 = 26;
const INFO_ROW: i32 = 16;
const ROWS: usize = 10;
const HEADER_TOP: i32 = 38;
const LIST_TOP: i32 = 62;
const CHIP: i32 = 38;
const CHIPS_LEFT: i32 = 328 - 4 * CHIP;
const COLUMNS: [(i32, &str, SortBy); 3] =
    [(214, "CPU", SortBy::Cpu), (282, "Memory", SortBy::Memory), (328, "GPU", SortBy::Gpu)];
const OPACITIES: [i32; 4] = [100, 85, 70, 50];
const SAMPLE: usize = 1;
const FADE: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Item { Pc, Settings, Opacity, Mini, Vertical, Lock, ClickThrough, Startup, Reset, TaskManager, Quit }

impl Item {
    fn label(self) -> &'static str {
        match self {
            Item::Pc => "This PC",
            Item::Settings => "Settings",
            Item::Opacity => "Opacity",
            Item::Mini => "Mini",
            Item::Vertical => "Vertical",
            Item::Lock => "Lock position",
            Item::ClickThrough => "Click-through",
            Item::Startup => "Start with Windows",
            Item::Reset => "Reset position",
            Item::TaskManager => "Open Task Manager",
            Item::Quit => "Quit Vitals",
        }
    }
}

const SETTINGS: [Item; 7] =
    [Item::Opacity, Item::Mini, Item::Vertical, Item::Lock, Item::ClickThrough, Item::Startup, Item::Reset];

pub(crate) struct Panel {
    pub window: Handle,
    menu: Vec<(Item, i32)>, // row and its logical top
    rows: usize,            // how many apps fit on this screen
    open: Option<Item>,     // the unfolded section, if any
    above: bool,            // whether the panel sits above the widget
    processes: Processes,
    samples: Vec<Usage>,
    names: HashMap<String, String>,
    info: Vec<(&'static str, String)>,
    sort: SortBy,
    hover: Option<Item>,
    samples_taken: u32,
    alpha: i32,
}

impl Panel {
    fn new(window: Handle) -> Panel {
        Panel {
            window, menu: Vec::new(), rows: ROWS, open: None, above: true, processes: Processes::new(), samples: Vec::new(),
            names: HashMap::new(), info: sensors::system_info(), sort: SortBy::Memory, hover: None,
            samples_taken: 0, alpha: 100,
        }
    }

    // Places the menu rows for whichever section is unfolded, listing as many apps as then still fit in
    // `room`. Returns the logical height.
    fn arrange(&mut self, room: i32) -> i32 {
        self.menu.clear();
        let mut y = 0;
        let add = |menu: &mut Vec<(Item, i32)>, item, y: &mut i32| { menu.push((item, *y)); *y += ACTION; };
        add(&mut self.menu, Item::Pc, &mut y);
        // One extra row for uptime.
        if self.open == Some(Item::Pc) { y += (self.info.len() as i32 + 1) * INFO_ROW + 6; }
        add(&mut self.menu, Item::Settings, &mut y);
        if self.open == Some(Item::Settings) {
            for item in SETTINGS { add(&mut self.menu, item, &mut y); }
        }
        add(&mut self.menu, Item::TaskManager, &mut y);
        add(&mut self.menu, Item::Quit, &mut y);
        y += 6;
        self.rows = logic::app_rows(room, LIST_TOP + 10 + y, ROW, ROWS as i32) as usize;
        let top = self.menu_top();
        for (_, row) in &mut self.menu { *row += top; }
        top + y
    }

    fn menu_top(&self) -> i32 { LIST_TOP + self.rows as i32 * ROW + 10 }

    fn item_at(&self, theme: &Theme, pixel_y: i32) -> Option<Item> {
        let inside = |y: i32| pixel_y >= theme.px(y) && pixel_y < theme.px(y + ACTION);
        self.menu.iter().find(|(_, y)| inside(*y)).map(|(item, _)| *item)
    }

    fn name(&mut self, usage: &Usage) -> String {
        self.names.entry(usage.name.clone()).or_insert_with(|| sensors::describe(usage)).clone()
    }
}

// `startup` is read from the registry by the caller, outside the borrow.
fn draw(app: &mut App, canvas: &Canvas, startup: bool) {
    let App { theme: t, settings, reading, panel, .. } = app;
    let Some(panel) = panel else { return };
    let rect = |x: i32, y: i32, w: i32, h: i32| Rect::new(t.px(x), t.px(y), t.px(w), t.px(h));
    let line = |y: i32| canvas.fill(Rect::new(t.px(8), t.px(y), t.px(WIDTH - 16), 1), t.line);
    let right = |text: &str, font, color, edge: i32, y: i32| {
        canvas.text(text, font, color, rect(edge - 200, y, 200, 18), ui::RIGHT)
    };
    let left = |text: &str, font, color, x: i32, y: i32| canvas.text(text, font, color, rect(x, y, 200, 18), 0);

    canvas.fill(rect(0, 0, WIDTH, 2000), t.back);
    left("Vitals", t.strong, t.text, 12, 12);
    if let (Some(used), Some(total)) = (reading.gpu_memory_used_mb, reading.gpu_memory_total_mb) {
        let text = format!("Video memory {:.1} / {:.1} GB", used as f64 / 1024.0, total as f64 / 1024.0);
        right(&text, t.small, t.dim, 328, 13);
    }
    line(HEADER_TOP - 4);

    left("Top apps", t.small, t.dim, 12, HEADER_TOP + 3);
    for (edge, name, by) in COLUMNS {
        right(name, t.small, if by == panel.sort { ACCENT } else { t.dim }, edge, HEADER_TOP + 3);
    }
    let biggest = logic::top(&panel.samples, panel.sort, panel.rows);
    for (i, usage) in biggest.iter().enumerate() {
        let y = LIST_TOP + i as i32 * ROW;
        let mut name = panel.name(usage);
        if usage.count > 1 { name += &format!(" ({})", usage.count); }
        canvas.text(&name, t.body, t.text, rect(12, y, 160, ROW), ui::ELLIPSIS);
        right(&format!("{:.1}%", usage.cpu), t.body, t.text, COLUMNS[0].0, y);
        let mb = usage.memory as f64 / (1u64 << 20) as f64;
        let memory = if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") };
        right(&memory, t.body, t.text, COLUMNS[1].0, y);
        right(&format!("{:.0}%", usage.gpu), t.body, t.text, COLUMNS[2].0, y);
    }

    line(panel.menu_top() - 5);
    for &(item, y) in &panel.menu {
        if panel.hover == Some(item) { canvas.fill(rect(4, y, WIDTH - 8, ACTION), t.hover); }
        left(item.label(), t.body, t.text, if SETTINGS.contains(&item) { 24 } else { 12 }, y + 5);
        if matches!(item, Item::Pc | Item::Settings) {
            right(if panel.open == Some(item) { "▾" } else { "▸" }, t.body, t.dim, 328, y + 5);
        }
        if item == Item::TaskManager { right("↗", t.body, t.dim, 328, y + 5); }
        if item == Item::Opacity {
            for (i, percent) in OPACITIES.iter().enumerate() {
                let chosen = settings.opacity == *percent;
                right(&format!("{percent}%"), if chosen { t.strong } else { t.body },
                      if chosen { ACCENT } else { t.dim }, CHIPS_LEFT + (i as i32 + 1) * CHIP, y + 5);
            }
        }
        let on = match item {
            Item::Mini => settings.mini,
            Item::Vertical => settings.vertical,
            Item::Lock => settings.pinned.is_some(),
            Item::ClickThrough => settings.click_through,
            Item::Startup => startup,
            _ => false,
        };
        if on { right("✓", t.strong, ACCENT, 328, y + 5); }
        if item == Item::Pc && panel.open == Some(Item::Pc) {
            let uptime = ("Running for", sensors::uptime());
            for (i, (label, value)) in panel.info.iter().chain(Some(&uptime)).enumerate() {
                let row = y + ACTION + i as i32 * INFO_ROW;
                left(label, t.small, t.dim, 24, row);
                canvas.text(value, t.small, t.text, rect(100, row, 228, INFO_ROW), ui::RIGHT | ui::ELLIPSIS);
            }
        }
    }
}

// Lays the panel out and returns its window and pixel size.
fn arrange() -> Option<(Handle, i32, i32)> {
    with(|app| {
        let area = ui::monitor(ui::window_rect(app.window)).1;
        let App { theme, panel, .. } = app;
        let panel = panel.as_mut()?;
        let height = panel.arrange((area.h as f64 / theme.scale) as i32);
        Some((panel.window, theme.px(WIDTH), theme.px(height)))
    })?
}

pub(crate) fn close() {
    let taken = with(|app| app.panel.take()).flatten();
    if let Some(panel) = taken { unsafe { DestroyWindow(panel.window); } }
}

pub(crate) fn toggle() {
    if with(|app| app.panel.is_some()) == Some(true) { return close(); }
    open(with(|app| app.is_visible()) == Some(true)); // tests keep the widget, and so the popup, hidden
}

/// Creates the panel next to the widget. With `show` false nothing appears, for tests.
pub(crate) fn open(show: bool) -> Option<Handle> {
    let (widget_window, gap) = with(|app| (app.window, app.theme.px(8)))?;
    ui::register_class(CLASS, proc);
    let window = ui::create_window(CLASS, WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED);
    let panel = Panel::new(window);
    with(|app| app.panel = Some(panel));
    let (_, w, h) = arrange()?;

    let anchor = ui::window_rect(widget_window);
    let area = ui::monitor(anchor).1;
    let x = (anchor.right() - w).min(area.right() - w).max(area.x);
    let mut y = anchor.y - h - gap;
    let above = y >= area.y;
    if !above { y = (anchor.bottom() + gap).min(area.bottom() - h).max(area.y); }
    let fade = show && ui::animations_enabled();
    let alpha = if fade { 0 } else { 100 };
    with(|app| if let Some(p) = app.panel.as_mut() { p.above = above; p.alpha = alpha; });
    unsafe {
        SetWindowPos(window, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        ui::set_alpha(window, alpha);
        ui::round_corners(window);
        if show {
            ShowWindow(window, 5);
            SetForegroundWindow(window);
            SetTimer(window, SAMPLE, 100, null()); // first sample soon, then slower
            if fade { SetTimer(window, FADE, 15, null()); }
        }
    }
    Some(window)
}

fn unfold(section: Item) {
    let Some(Some((window, above))) = with(|app| app.panel.as_mut().map(|p| {
        p.open = if p.open == Some(section) { None } else { Some(section) };
        (p.window, p.above)
    })) else { return };
    let before = ui::window_rect(window);
    let Some((_, w, h)) = arrange() else { return };
    let y = crate::logic::unfold_top(above, before, h, ui::monitor(before).1);
    unsafe { SetWindowPos(window, HWND_TOPMOST, before.x, y, w, h, SWP_NOACTIVATE); }
}

// A click either sorts by a column header or picks a menu row (with the opacity chip under it, if any).
fn hit(px: i32, py: i32) -> Option<(Item, Option<i32>)> {
    with(|app| {
        let App { theme: t, panel, .. } = app;
        let panel = panel.as_mut()?;
        let (x, y) = ((px as f64 / t.scale) as i32, (py as f64 / t.scale) as i32);
        if (HEADER_TOP..LIST_TOP).contains(&y) && x > COLUMNS[0].0 - 56 {
            panel.sort = COLUMNS.iter().find(|c| x <= c.0).map_or(SortBy::Gpu, |c| c.2);
            return None;
        }
        let item = panel.item_at(t, py)?;
        let chips = CHIPS_LEFT..CHIPS_LEFT + 4 * CHIP;
        Some((item, chips.contains(&x).then(|| OPACITIES[((x - CHIPS_LEFT) / CHIP) as usize])))
    })?
}

fn click(window: Handle, px: i32, py: i32) {
    let Some((item, chip)) = hit(px, py) else { return widget::invalidate(window) };
    let Some((mini, vertical, locked, through)) = with(|app| {
        let s = &app.settings;
        (s.mini, s.vertical, s.pinned.is_some(), s.click_through)
    }) else { return };
    match item {
        Item::Pc | Item::Settings => unfold(item),
        Item::Opacity => if let Some(percent) = chip { widget::set_opacity(percent) },
        Item::Mini => widget::reshape(|s| s.mini = !mini),
        Item::Vertical => widget::reshape(|s| s.vertical = !vertical),
        Item::Lock => widget::set_locked(!locked),
        Item::ClickThrough => widget::set_click_through(!through),
        Item::Startup => widget::set_starts_with_windows(!widget::starts_with_windows()),
        Item::Reset => widget::reset_position(),
        Item::TaskManager => return task_manager(),
        Item::Quit => {
            if let Some(main) = with(|app| app.window) { unsafe { DestroyWindow(main); } }
            return;
        }
    }
    widget::invalidate(window);
}

// Full path, so a planted Taskmgr.exe cannot be picked up instead.
fn task_manager() {
    let mut directory = [0u16; 260];
    unsafe { GetSystemDirectoryW(directory.as_mut_ptr(), 260); }
    let path = wide(&format!(r"{}\Taskmgr.exe", narrow(&directory)));
    // 32 or less means it failed, for example the user declined the elevation prompt.
    if unsafe { ShellExecuteW(0, wide("open").as_ptr(), path.as_ptr(), null(), null(), 1) } > 32 { close(); }
}

unsafe extern "system" fn proc(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize {
    let (x, y) = ui::mouse(lparam);
    match message {
        WM_PAINT => {
            let now = ui::window_rect(window);
            let startup = widget::starts_with_windows();
            ui::paint(window, now.w, now.h, |canvas| { with(|app| draw(app, canvas, startup)); });
        }
        WM_ERASEBKGND => return 1,
        WM_TIMER if wparam == SAMPLE => {
            let interval = with(|app| app.panel.as_mut().map(|p| {
                p.samples = p.processes.sample();
                p.samples_taken += 1;
                if p.samples_taken == 1 { 600 } else { 2000 }
            })).flatten();
            if let Some(interval) = interval { SetTimer(window, SAMPLE, interval, null()); }
            widget::invalidate(window);
        }
        WM_TIMER if wparam == FADE => {
            let alpha = with(|app| app.panel.as_mut().map(|p| { p.alpha = (p.alpha + 20).min(100); p.alpha })).flatten();
            ui::set_alpha(window, alpha.unwrap_or(100));
            if alpha.is_none_or(|a| a >= 100) { KillTimer(window, FADE); }
        }
        WM_MOUSEMOVE => {
            let changed = with(|app| {
                let App { theme, panel, .. } = app;
                let panel = panel.as_mut()?;
                let next = panel.item_at(theme, y);
                (std::mem::replace(&mut panel.hover, next) != next).then_some(())
            }).flatten();
            if changed.is_some() { widget::invalidate(window); }
        }
        WM_LBUTTONUP => click(window, x, y),
        WM_ACTIVATE if wparam & 0xFFFF == 0 => {
            with(|app| app.dismissed = Some(std::time::Instant::now()));
            PostMessageW(window, WM_CLOSE, 0, 0);
        }
        WM_KEYDOWN if wparam == 0x1B => close(),
        WM_CLOSE => close(),
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    0
}

#[cfg(all(test, window_tests))]
mod tests;
