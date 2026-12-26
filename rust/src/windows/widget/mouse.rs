//! Clicking and dragging.
use super::*;

pub(super) struct Drag { offset: (i32, i32), moved: bool, focus_before: Handle }

pub(super) fn mouse_down(x: i32, y: i32) {
    let Some(window) = with(|app| {
        app.panel_was_open = app.panel.is_some();
        let button = app.face.close_area().contains(x, y) || app.face.minimise_area().contains(x, y)
            || app.face.grip_area().contains(x, y);
        (app.face.settings.pinned.is_none() && !button).then_some(app.window)
    }).flatten() else { return };
    // Only the foreground window can capture the mouse; without this a fast drag slips off.
    let focus_before = unsafe { GetForegroundWindow() };
    unsafe { SetForegroundWindow(window); SetCapture(window); }
    with(|app| app.drag = Some(Drag { offset: (x, y), moved: false, focus_before }));
}

pub(super) fn mouse_move(window: Handle) {
    let (hover_started, target) = with(|app| {
        let started = !app.face.hovered;
        app.face.hovered = true;
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor); }
        let now = ui::window_rect(app.window);
        let target = app.drag.as_mut().and_then(|drag| {
            let next = Point { x: cursor.x - drag.offset.0, y: cursor.y - drag.offset.1 };
            drag.moved |= (next.x - now.x).abs() + (next.y - now.y).abs() >= unsafe { GetSystemMetrics(68) };
            drag.moved.then_some(next)
        });
        (started, target)
    }).unwrap_or((false, None));
    if hover_started {
        let size = std::mem::size_of::<TRACKMOUSEEVENT>() as u32;
        let mut track = TRACKMOUSEEVENT { size, flags: 2, window, hover_time: 0 };
        unsafe { TrackMouseEvent(&mut track); }
        invalidate(window);
    }
    if let Some(to) = target {
        unsafe { SetWindowPos(window, HWND_TOPMOST, to.x, to.y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); }
    }
}

pub(super) enum Click { Dropped(Handle), Close, Minimise, Restore, Panel, Nothing }

pub(super) fn mouse_up(window: Handle, x: i32, y: i32) {
    let drag = with(|app| app.drag.take()).flatten();
    if drag.is_some() { unsafe { ReleaseCapture(); } }
    let here = ui::window_rect(window).point();
    let click = with(|app| {
        // A click on the widget toggles the popup; if it has just closed by losing focus, leave it closed.
        let popup = if app.panel.is_some() || !app.panel_was_open { Click::Panel } else { Click::Nothing };
        match drag {
            Some(drag) if drag.moved => {
                app.face.settings.free = Some(here);
                app.save();
                Click::Dropped(drag.focus_before)
            }
            _ if app.face.grip_area().contains(x, y) => popup,
            _ if app.face.close_area().contains(x, y) => Click::Close,
            _ if app.face.minimise_area().contains(x, y) => Click::Minimise,
            _ if app.face.settings.mini => Click::Restore,
            _ => popup,
        }
    });
    match click {
        Some(Click::Dropped(focus)) => { place(true); unsafe { SetForegroundWindow(focus); } }
        Some(Click::Close) => { panel::close(); conceal(); }
        Some(Click::Minimise) => reshape(|s| s.mini = true),
        Some(Click::Restore) => reshape(|s| s.mini = false),
        Some(Click::Panel) => panel::toggle(),
        _ => {}
    }
}
