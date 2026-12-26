//! The popup's window. What is in it and how it looks is in popup.rs.
use crate::face::Face;
use crate::gpu;
use crate::popup::{Facts, Hit, Item, Popup, WIDTH};
use crate::sensors::{self, Processes};
use crate::ui;
use crate::update;
use crate::upgrade;
use crate::widget::{self, with, App};
use crate::win::*;
use std::ptr::null;

const CLASS: &str = "VitalsPanel";
const SAMPLE: usize = 1;
const FADE: usize = 2;

pub(crate) struct Panel {
    pub window: Handle,
    pub popup: Popup,
    processes: Processes,
    samples_taken: u32,
    alpha: i32,
}

impl Panel {
    fn new(window: Handle) -> Panel {
        let facts = Facts {
            info: sensors::system_info(), available: sensors::available(), gpus: gpu::names(), shortcut: true, task_manager: true, self_update: upgrade::can_install(),
        };
        let popup = Popup::new(facts, widget::starts_with_windows());
        Panel { window, popup, processes: Processes::new(), samples_taken: 0, alpha: 100 }
    }
}

fn parts(app: &mut App) -> Option<(&Face, &mut Panel)> { Some((&app.face, app.panel.as_mut()?)) }

// Lays the panel out and returns its window and pixel size.
fn arrange() -> Option<(Handle, i32, i32)> {
    with(|app| {
        let area = ui::monitor(ui::window_rect(app.window)).1;
        let (face, panel) = parts(app)?;
        let height = panel.popup.arrange(face, (area.h as f64 / face.theme.scale) as i32);
        Some((panel.window, face.theme.px(WIDTH), face.theme.px(height)))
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
    let (widget_window, gap) = with(|app| (app.window, app.face.theme.px(8)))?;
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
    with(|app| if let Some(p) = app.panel.as_mut() { p.popup.above = above; p.alpha = alpha; });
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

// Gives the window the size its contents now need, growing away from the widget.
fn resize() {
    let Some((window, w, h)) = arrange() else { return };
    let above = with(|app| app.panel.as_ref().is_some_and(|p| p.popup.above)) == Some(true);
    let before = ui::window_rect(window);
    let y = crate::logic::unfold_top(above, before, h, ui::monitor(before).1);
    unsafe { SetWindowPos(window, HWND_TOPMOST, before.x, y, w, h, SWP_NOACTIVATE); }
}

fn click(window: Handle, px: i32, py: i32) {
    let Some(Some(hit)) = with(|app| parts(app).map(|(face, panel)| panel.popup.hit(&face.theme, px, py))) else { return };
    match hit {
        Hit::Item(item) => return choose(window, item),
        Hit::Opacity(percent) => widget::set_opacity(percent),
        Hit::Show(metric) => { widget::toggle_metric(metric); resize(); }
        Hit::End(name) => {
            let ended = with(|app| app.panel.as_ref().map(|p| sensors::end(&name, &p.popup.samples))).flatten();
            if ended == Some(false) { widget::say(&format!("Windows did not let Vitals end all of {name}.")); }
            unsafe { SetTimer(window, SAMPLE, 100, null()); } // show the list without it
        }
        Hit::Redraw | Hit::Nothing => {}
    }
    widget::invalidate(window);
}

fn choose(window: Handle, item: Item) {
    let Some(s) = with(|app| app.face.settings.clone()) else { return };
    match item {
        Item::Pc | Item::Settings => {
            with(|app| if let Some(p) = app.panel.as_mut() { p.popup.unfold(item) });
            resize();
        }
        Item::Mini => widget::reshape(|s| s.mini = !s.mini),
        Item::Vertical => widget::reshape(|s| s.vertical = !s.vertical),
        Item::Lock => widget::set_locked(s.pinned.is_none()),
        Item::ClickThrough => widget::set_click_through(!s.click_through),
        Item::Alert => widget::set_alert(!s.alert),
        Item::Shortcut => widget::set_shortcut(!s.shortcut),
        Item::Graphics => {
            let next = with(|app| app.panel.as_ref().and_then(|p| p.popup.next_gpu(s.gpu.as_deref()))).flatten();
            widget::set_gpu(next);
        }
        Item::Startup => {
            widget::set_starts_with_windows(!widget::starts_with_windows());
            let on = widget::starts_with_windows();
            with(|app| if let Some(p) = app.panel.as_mut() { p.popup.startup = on });
        }
        Item::Reset => widget::reset_position(),
        Item::TaskManager => return task_manager(),
        Item::Update => {
            let Some(main) = with(|app| app.window) else { return };
            // Posting a message is safe from the thread that brings the answer.
            if update::clicked(move || unsafe { PostMessageW(main, widget::UPDATE_MESSAGE, 0, 0); }) { return download_page(); }
        }
        Item::Quit => {
            if let Some(main) = with(|app| app.window) { unsafe { DestroyWindow(main); } }
            return;
        }
        Item::Show | Item::Opacity => {} // their chips say what was meant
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

fn download_page() {
    unsafe { ShellExecuteW(0, wide("open").as_ptr(), wide(update::PAGE).as_ptr(), null(), null(), 1); }
    close();
}

fn track_leave(window: Handle) {
    let size = std::mem::size_of::<TRACKMOUSEEVENT>() as u32;
    unsafe { TrackMouseEvent(&mut TRACKMOUSEEVENT { size, flags: 2, window, hover_time: 0 }); }
}

fn point_at(window: Handle, y: Option<i32>) {
    let changed = with(|app| parts(app).map(|(face, panel)| panel.popup.point_at(&face.theme, y))).flatten();
    if changed == Some(true) { widget::invalidate(window); }
}

unsafe extern "system" fn proc(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize {
    let (x, y) = ui::mouse(lparam);
    match message {
        WM_PAINT => {
            let now = ui::window_rect(window);
            ui::paint(window, now.w, now.h, |canvas| {
                with(|app| if let Some((face, panel)) = parts(app) { panel.popup.draw(face, canvas) });
            });
        }
        WM_ERASEBKGND => return 1,
        WM_TIMER if wparam == SAMPLE => {
            let interval = with(|app| app.panel.as_mut().map(|p| {
                if p.popup.asking.is_none() { p.popup.samples = p.processes.sample(); } // the list holds still for an answer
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
            track_leave(window);
            point_at(window, Some(y));
        }
        WM_MOUSELEAVE => point_at(window, None),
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
