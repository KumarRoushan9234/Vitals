//! The widget window, its tray icon and the app's state.
use crate::face::Face;
use crate::logic::{self, Point, Rect, Settings};
use crate::panel::{self, Panel};
use crate::reading::{Alarm, Metric, Metrics, Reading};
use crate::sensors::Sensors;
use crate::ui::{self, Canvas, Theme, ACCENT};
use crate::win::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::time::Instant;

mod actions;
mod drawing;
mod mouse;
mod note;
mod shell;

pub(crate) use actions::*;
pub(crate) use shell::{place, say};
use drawing::*;
use mouse::*;
use shell::*;

const CLASS: &str = "VitalsWidget";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const READ: usize = 1;
const PLACE: usize = 2;
const FRAME: usize = 3;
const REACH: usize = 4; // watches for the pointer on the grip while click-through
const SAME_CLICK_MS: u128 = 500; // a tray click this soon after losing focus is what closed the popup
const READ_MS: u32 = 2000;
const PLACE_MS: u32 = 1000; // the taskbar tells us when it moves; this catches the rest
const MORPH_MS: f64 = 160.0;
pub(crate) const TRAY_MESSAGE: u32 = WM_APP + 1;
pub(crate) const UPDATE_MESSAGE: u32 = WM_APP + 2; // the answer about updates is in

pub(crate) struct App {
    pub window: Handle,
    pub face: Face,
    pub panel: Option<Panel>,
    note: Option<note::Note>,
    pub panel_was_open: bool,
    pub dismissed: Option<Instant>, // when the popup last closed because it lost focus
    sensors: Sensors,
    settings_path: PathBuf,
    drag: Option<Drag>,
    visible: bool,
    pub hidden: bool,      // tucked away with the cross; still running
    told_hidden: bool,     // whether the "still running" note has been shown
    alarm: Alarm,
    hooks: Vec<Handle>,
    morph: Option<(Instant, Rect, Rect)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// Runs a closure on the app. Never call anything inside it that sends window messages:
/// Windows would call back into us while the state is still borrowed.
pub(crate) fn with<R>(work: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(work))
}

impl App {
    fn save(&mut self) {
        if let Err(error) = logic::save(&self.settings_path, &self.face.settings.serialize()) {
            tray(self.window, 1, Some(&format!("Vitals could not save settings: {error}")));
        }
    }

    pub fn is_visible(&self) -> bool { self.visible }

    // A warning needs the temperature even when it is not on show.
    fn wanted(&self) -> Metrics {
        let watched = if self.face.settings.alert { Metrics::of(&[Metric::Gpu]) } else { Metrics::NONE };
        self.face.settings.show.and(watched)
    }

    #[cfg(all(test, window_tests))]
    pub fn pretend_visible(&mut self) { (self.visible, self.face.moving) = (true, true); }

    #[cfg(all(test, window_tests))]
    pub fn is_still(&self) -> bool { !self.face.gliding() && self.morph.is_none() }
}

pub(crate) fn invalidate(window: Handle) { unsafe { InvalidateRect(window, null(), 0); } }

fn read_sensors() {
    let Some(reading) = with(|app| app.sensors.read(app.wanted(), app.face.settings.gpu.as_deref())) else { return };
    apply(reading);
    let warning = with(|app| app.face.settings.alert.then(|| app.alarm.check(&reading)).flatten().map(|text| (app.window, text)));
    if let Some(Some((window, text))) = warning { tray(window, 1, Some(&text)); }
}

/// Puts a reading on screen, starting the animation if it calls for one.
pub(crate) fn apply(reading: Reading) {
    let Some((window, changed, frames)) = with(|app| {
        let (changed, frames) = app.face.show(reading);
        (app.window, changed, frames)
    }) else { return };
    if let Some(interval) = frames { unsafe { SetTimer(window, FRAME, interval, null()); } }
    if changed { invalidate(window); }
}

unsafe extern "system" fn proc(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize {
    let (x, y) = ui::mouse(lparam);
    match message {
        WM_PAINT => {
            let now = ui::window_rect(window); // mid-animation the window is between sizes
            let size = with(|app| app.face.size()).unwrap_or((1, 1));
            ui::paint(window, now.w.max(size.0), now.h.max(size.1), |canvas| { with(|app| app.face.draw(canvas)); });
        }
        WM_ERASEBKGND => return 1,
        WM_TIMER => match wparam {
            READ => {
                read_sensors();
                SetTimer(window, READ, READ_MS, null()); // the first one comes sooner
            }
            PLACE => reposition(true),
            FRAME => frame(),
            REACH => {
                let mut cursor = POINT::default();
                GetCursorPos(&mut cursor);
                follow_pointer(cursor.x, cursor.y);
            }
            _ => {}
        },
        WM_LBUTTONDOWN => mouse_down(x, y),
        WM_MOUSEMOVE => mouse_move(window),
        WM_MOUSELEAVE => { with(|app| app.face.hovered = false); invalidate(window); }
        WM_LBUTTONUP => mouse_up(window, x, y),
        WM_RBUTTONUP => panel::toggle(),
        TRAY_MESSAGE => if matches!(lparam as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
            let just = with(|app| app.dismissed.take().is_some_and(|at| at.elapsed().as_millis() < SAME_CLICK_MS));
            // While hidden, a plain click brings the widget back; a right click still opens the popup.
            if lparam as u32 == WM_LBUTTONUP && with(|app| app.hidden) == Some(true) { reveal(); }
            else if just != Some(true) {
                if with(|app| app.hidden) == Some(true) { read_sensors(); } // the popup shows current figures
                panel::toggle()
            }
        },
        UPDATE_MESSAGE => if let Some(Some(popup)) = with(|app| app.panel.as_ref().map(|p| p.window)) { invalidate(popup); },
        WM_SETTINGCHANGE => { with(|app| app.face.theme.reload()); invalidate(window); }
        WM_HOTKEY => if with(|app| app.hidden) == Some(true) { reveal(); } else { panel::close(); conceal(); },
        WM_DPICHANGED => rescale(window, (wparam & 0xFFFF) as f64 / 96.0),
        WM_CLOSE => { DestroyWindow(window); }
        WM_DESTROY => {
            unhook();
            panel::close();
            note::close();
            tray(window, 2, None);
            PostQuitMessage(0);
        }
        _ => {
            // Explorer restarted and lost our tray icon.
            if message != 0 && message == TASKBAR_CREATED.get() {
                tray(window, 0, None);
                hook_taskbar();
            }
            return DefWindowProcW(window, message, wparam, lparam);
        }
    }
    0
}

/// Creates the widget. With `visible` false nothing appears on screen, for tests and measuring.
pub(crate) fn create(visible: bool) -> Handle {
    unsafe { SetProcessDpiAwarenessContext(-4); } // sharp on every screen, whatever its scale
    let settings_path = std::env::current_exe().unwrap_or_default().with_file_name("settings.txt");
    let settings = Settings::parse(&std::fs::read_to_string(&settings_path).unwrap_or_default());
    ui::register_class(CLASS, proc);
    let mut ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
    if settings.click_through { ex |= WS_EX_TRANSPARENT; }
    let window = ui::create_window(CLASS, ex);
    let scale = unsafe { GetDpiForWindow(window) }.max(96) as f64 / 96.0;
    let mut face = Face::new(Theme::new(scale), settings);
    face.moving = visible;
    let app = App {
        window, face, panel: None, note: None, panel_was_open: false, dismissed: None,
        sensors: Sensors::new(), settings_path, drag: None, visible, hidden: false, told_hidden: false, alarm: Alarm::default(),
        hooks: Vec::new(), morph: None,
    };
    let (w, h) = app.face.size();
    let opacity = app.face.settings.opacity;
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    unsafe {
        SetWindowPos(window, HWND_TOPMOST, 0, 0, w, h, SWP_NOMOVE | SWP_NOACTIVATE);
        ui::set_alpha(window, opacity);
        ui::round_corners(window);
        read_sensors();
        place(true);
        SetTimer(window, READ, 500, null()); // usage is a rate, so the first figures need a second look
        SetTimer(window, PLACE, PLACE_MS, null());
        if with(|app| app.face.settings.click_through) == Some(true) { SetTimer(window, REACH, 100, null()); }
        if visible {
            TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
            tray(window, 0, None);
            hook_taskbar();
            if with(|app| app.face.settings.shortcut) == Some(true) { set_shortcut(true); }
            ShowWindow(window, 8); // shown without taking focus
        }
    }
    window
}

// Sleeps until there is a message, or until a second Vitals asks this one to show itself.
fn pump(show_request: Handle) {
    const ANY_INPUT: u32 = 0x4FF;
    let count = (show_request != 0) as u32;
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        loop {
            if MsgWaitForMultipleObjects(count, &show_request, 0, u32::MAX, ANY_INPUT) == 0 && count == 1 { reveal(); }
            while PeekMessageW(&mut message, 0, 0, 0, 1) != 0 {
                if message.message == WM_QUIT { return; }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

pub fn run() {
    // Shared with the C# version, so only one of them runs at a time.
    let mutex = unsafe { CreateMutexW(null_mut(), 1, wide("Vitals.SingleInstance").as_ptr()) };
    let taken = mutex == 0 || unsafe { GetLastError() } == 183;
    // Also shared: a second start asks the running one to show its widget again.
    let request = unsafe { CreateEventW(null(), 0, 0, wide("Vitals.Show").as_ptr()) };
    if taken {
        unsafe { SetEvent(request); }
        return;
    }
    create(true);
    pump(request);
}

/// Runs the widget without showing it, to measure what it costs while idle.
pub fn run_hidden(seconds: u64) {
    let window = create(false);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(seconds));
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0); }
    });
    pump(0);
}
