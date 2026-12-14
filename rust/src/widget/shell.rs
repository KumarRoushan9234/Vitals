//! Where the widget sits, and the tray icon.
use super::*;

/// Moves the widget where it belongs. `raise` also puts it back above other topmost windows.
pub(crate) fn place(raise: bool) {
    let taskbar = taskbar();
    let fullscreen = fullscreen_app_active();
    let target = with(|app| {
        let metric = |i| unsafe { GetSystemMetrics(i) };
        let all = Rect::new(metric(76), metric(77), metric(78), metric(79));
        let screen = Rect::new(0, 0, metric(0), metric(1));
        let now = ui::window_rect(app.window);
        let target = logic::choose(&app.settings, all, screen, taskbar, fullscreen, now.w, now.h, app.theme.px(10));
        (app.window, target, raise || target != now.point())
    });
    // Only touch the window to move it, or now and then so other topmost windows do not bury us.
    if let Some((window, target, true)) = target {
        unsafe { SetWindowPos(window, HWND_TOPMOST, target.x, target.y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); }
    }
}

pub(super) fn set_bounds(window: Handle, r: Rect) {
    unsafe { SetWindowPos(window, HWND_TOPMOST, r.x, r.y, r.w, r.h, SWP_NOACTIVATE); }
}

pub(super) fn taskbar() -> Rect {
    // Tests must not depend on whether the real taskbar happens to be showing; logic.rs covers that.
    if cfg!(test) { return Rect::default(); }
    let window = unsafe { FindWindowW(wide("Shell_TrayWnd").as_ptr(), null()) };
    if window == 0 { Rect::default() } else { ui::window_rect(window) }
}

pub(super) fn fullscreen_app_active() -> bool {
    unsafe {
        let window = GetForegroundWindow();
        if window == 0 { return false; }
        let mut name = [0u16; 256];
        GetClassNameW(window, name.as_mut_ptr(), 256);
        let shell = ["Progman", "WorkerW", "Shell_TrayWnd", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow"];
        if shell.contains(&narrow(&name).as_str()) { return false; }
        // A maximized window with a title bar is not fullscreen, even when it covers the whole screen.
        let caption = 0x00C0_0000;
        let maximized = IsZoomed(window) != 0 && GetWindowLongPtrW(window, GWL_STYLE) & caption == caption;
        let screen = Rect::new(0, 0, GetSystemMetrics(0), GetSystemMetrics(1));
        !maximized && ui::window_rect(window).covers(&screen)
    }
}

// message: 0 add, 1 modify (with a balloon), 2 delete
pub(super) fn tray(window: Handle, message: u32, balloon: Option<&str>) {
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.window = window;
        data.id = 1;
        data.flags = 0x1 | 0x2 | 0x4; // message, icon, tooltip
        data.message = TRAY_MESSAGE;
        let size = GetSystemMetrics(49);
        data.icon = match LoadImageW(GetModuleHandleW(null()), 1, 1, size, size, 0) {
            0 => LoadIconW(0, 32512),
            icon => icon,
        };
        copy(&mut data.tip, "Vitals");
        if let Some(text) = balloon {
            data.flags |= 0x10;
            data.info_flags = 1; // information
            copy(&mut data.info, text);
            copy(&mut data.info_title, "Vitals");
        }
        Shell_NotifyIconW(message, &data);
    }
}

pub(super) fn copy<const N: usize>(into: &mut [u16; N], text: &str) {
    for (slot, unit) in into.iter_mut().zip(text.encode_utf16().take(N - 1)) { *slot = unit; }
}

pub(super) fn reposition() {
    let free = with(|app| {
        // A lost mouse-up must not leave the widget stuck in a drag.
        if unsafe { GetKeyState(1) } >= 0 { app.drag = None; }
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor); }
        app.ticks += 1;
        // Never move from under the pointer, during a drag or mid-animation.
        let busy = app.drag.is_some() || app.morph.is_some() || ui::window_rect(app.window).contains(cursor.x, cursor.y);
        (!busy).then_some(app.ticks % TOPMOST_TICKS == 0)
    });
    if let Some(Some(raise)) = free { place(raise); }
}
