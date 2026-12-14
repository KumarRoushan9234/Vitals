//! What the popup and the cross can change.
use super::*;

/// Takes the widget off the screen. Vitals carries on: the tray icon, or opening it again, brings it back.
pub(crate) fn conceal() {
    let Some((window, tell)) = with(|app| {
        app.hidden = true;
        app.hovered = false;
        app.drag = None;
        app.glide = None;
        app.morph = None;
        (app.window, app.visible && !std::mem::replace(&mut app.told_hidden, true))
    }) else { return };
    unsafe {
        ShowWindow(window, 0);
        KillTimer(window, READ); // nothing to read for while nobody is looking
        KillTimer(window, FRAME);
    }
    if tell { note::open(true); }
    else if with(|app| !app.visible) == Some(true) { note::open(false); } // tests look for it
}

pub(crate) fn reveal() {
    let Some((window, visible)) = with(|app| (app.hidden && { app.hidden = false; true }).then_some((app.window, app.visible))).flatten()
    else { return };
    note::close();
    read_sensors();
    set_bounds_to_size(window);
    place(true);
    unsafe {
        SetTimer(window, READ, 2000, null());
        if visible { ShowWindow(window, 8); }
    }
    invalidate(window);
}

// Hiding in the middle of a resize animation leaves the window between sizes.
pub(super) fn set_bounds_to_size(window: Handle) {
    let Some((w, h)) = with(|app| app.size()) else { return };
    unsafe { SetWindowPos(window, HWND_TOPMOST, 0, 0, w, h, SWP_NOMOVE | SWP_NOACTIVATE); }
}

/// Changes a setting that alters the widget's size, growing or shrinking towards the nearest screen corner.
pub(crate) fn reshape(change: impl FnOnce(&mut Settings)) {
    let Some(window) = with(|app| app.window) else { return };
    let old = ui::window_rect(window);
    let screen = ui::monitor(old).0;
    let Some((target, animate)) = with(|app| {
        change(&mut app.settings);
        let (w, h) = app.size();
        let corner = logic::resize(old, w, h, screen);
        let target = Rect::new(corner.x, corner.y, w, h);
        let settings = &mut app.settings;
        for point in [&mut settings.free, &mut settings.pinned].into_iter().flatten() {
            *point = logic::resize(Rect::new(point.x, point.y, old.w, old.h), w, h, screen);
        }
        app.save();
        let animate = app.visible && !app.hidden && ui::animations_enabled();
        app.morph = animate.then(|| (Instant::now(), old, target));
        (target, animate)
    }) else { return };
    if animate {
        unsafe { SetTimer(window, FRAME, 33, null()); }
    } else {
        set_bounds(window, target);
        place(true);
    }
    invalidate(window);
}

pub(crate) fn set_opacity(percent: i32) {
    if let Some(window) = with(|app| { app.settings.opacity = percent; app.save(); app.window }) {
        ui::set_alpha(window, percent);
    }
}

pub(crate) fn set_locked(locked: bool) {
    let Some(window) = with(|app| app.window) else { return };
    let here = ui::window_rect(window).point();
    with(|app| { app.settings.pinned = locked.then_some(here); app.save(); });
    place(true);
}

pub(crate) fn set_click_through(on: bool) {
    let Some(window) = with(|app| app.window) else { return };
    reshape(|s| s.click_through = on); // the mini widget grows or loses its grip
    pass_through(window, on);
    unsafe {
        if on { SetTimer(window, REACH, 100, null()); } else { KillTimer(window, REACH); }
    }
}

/// While click-through, lets the mouse reach the widget only when the pointer (in screen pixels) is on the grip.
pub(crate) fn follow_pointer(x: i32, y: i32) {
    let Some((window, through)) = with(|app| {
        let at = ui::window_rect(app.window);
        (app.window, app.settings.click_through && !app.grip_area().contains(x - at.x, y - at.y))
    }) else { return };
    pass_through(window, through);
}

pub(super) fn pass_through(window: Handle, on: bool) {
    unsafe {
        let now = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let other = now & !(WS_EX_TRANSPARENT as isize);
        let next = if on { other | WS_EX_TRANSPARENT as isize } else { other };
        if next != now { SetWindowLongPtrW(window, GWL_EXSTYLE, next); }
    }
}

pub(crate) fn reset_position() {
    with(|app| { app.settings.free = None; app.settings.pinned = None; app.save(); });
    place(true);
}

pub(crate) fn starts_with_windows() -> bool { reg_string(HKCU, RUN_KEY, "Vitals").is_some() }

pub(crate) fn set_starts_with_windows(on: bool) {
    with(|app| { app.settings.startup = on; app.save(); }); // remembered, so an update leaves it alone
    let (path, name) = (wide(RUN_KEY), wide("Vitals"));
    unsafe {
        if !on {
            RegDeleteKeyValueW(HKCU, path.as_ptr(), name.as_ptr());
        } else if let Ok(exe) = std::env::current_exe() {
            let value = wide(&format!("\"{}\"", exe.display()));
            RegSetKeyValueW(HKCU, path.as_ptr(), name.as_ptr(), 1, value.as_ptr().cast(), (value.len() * 2) as u32);
        }
    }
}
