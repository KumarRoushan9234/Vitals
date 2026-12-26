//! The small "still running" note that takes the widget's place for a moment. Clicking it brings the widget back.
use super::*;

const CLASS: &str = "VitalsNote";
const WIDTH: i32 = 172;
const HEIGHT: i32 = 28;
const HOLD_MS: u32 = 2500;
const STEP_MS: u32 = 30;
const STEP: i32 = 15; // percent of opacity per step
const TIMER: usize = 1;

pub(super) struct Note { pub window: Handle, shown_for: u32, alpha: i32 }

/// Puts the note where the widget's bottom right corner is. With `show` false nothing appears, for tests.
pub(super) fn open(show: bool) {
    close();
    let Some((widget, w, h)) = with(|app| (app.window, app.face.theme.px(WIDTH), app.face.theme.px(HEIGHT))) else { return };
    ui::register_class(CLASS, proc);
    let window = ui::create_window(CLASS, WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED);
    let anchor = ui::window_rect(widget);
    let screen = ui::monitor(anchor).0;
    let x = (anchor.right() - w).min(screen.right() - w).max(screen.x);
    let y = (anchor.bottom() - h).max(screen.y);
    let alpha = if ui::animations_enabled() { 0 } else { 100 };
    with(|app| app.note = Some(Note { window, shown_for: 0, alpha }));
    unsafe {
        SetWindowPos(window, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        ui::set_alpha(window, alpha);
        ui::round_corners(window);
        if show {
            ShowWindow(window, 8); // shown without taking focus
            SetTimer(window, TIMER, STEP_MS, null());
        }
    }
}

pub(super) fn close() {
    let taken = with(|app| app.note.take()).flatten();
    if let Some(note) = taken { unsafe { DestroyWindow(note.window); } }
}

// Fades in, stays a moment, fades out.
fn advance(window: Handle) {
    let animate = ui::animations_enabled();
    let Some(Some(alpha)) = with(|app| {
        let note = app.note.as_mut()?;
        note.shown_for += STEP_MS;
        note.alpha = if note.shown_for < HOLD_MS { (note.alpha + STEP).min(100) }
                     else if animate { note.alpha - STEP }
                     else { 0 };
        Some(note.alpha)
    }) else { return };
    if alpha > 0 { ui::set_alpha(window, alpha); } else { close(); }
}

impl App {
    #[cfg(all(test, window_tests))]
    pub(crate) fn note_window(&self) -> Option<Handle> { self.note.as_ref().map(|note| note.window) }

    pub(crate) fn draw_note(&self, canvas: &Canvas) {
        let t = &self.face.theme;
        canvas.fill(Rect::new(0, 0, t.px(WIDTH), t.px(HEIGHT)), t.back);
        canvas.text("●", t.small, ACCENT, Rect::new(t.px(12), t.px(6), t.px(14), t.px(16)), 0);
        canvas.text("Still running in the tray", t.body, t.text, Rect::new(t.px(28), t.px(5), t.px(WIDTH - 28), t.px(18)), 0);
    }
}

unsafe extern "system" fn proc(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize {
    match message {
        WM_PAINT => {
            let now = ui::window_rect(window);
            ui::paint(window, now.w, now.h, |canvas| { with(|app| app.draw_note(canvas)); });
        }
        WM_ERASEBKGND => return 1,
        WM_TIMER if wparam == TIMER => advance(window),
        WM_LBUTTONUP => reveal(),
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    0
}
