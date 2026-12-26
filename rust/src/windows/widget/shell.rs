//! Where the widget sits, and the tray icon.
use super::*;

/// Moves the widget where it belongs. `raise` also puts it back above other topmost windows.
pub(crate) fn place(raise: bool) {
    // The screen it was put on, or the main one while it sits in its corner.
    let Some((window, chosen)) = with(|app| (app.window, app.face.settings.pinned.or(app.face.settings.free))) else { return };
    let now = ui::window_rect(window);
    let main = Rect::new(0, 0, unsafe { GetSystemMetrics(0) }, unsafe { GetSystemMetrics(1) });
    let screen = chosen.map_or(main, |at| ui::monitor(Rect::new(at.x, at.y, now.w, now.h)).0);
    let (taskbar, fullscreen) = (taskbar(screen), fullscreen_app_active(screen));
    let Some(target) = with(|app| {
        logic::choose(&app.face.settings, screen, taskbar, fullscreen, now.w, now.h, app.face.theme.px(10))
    }) else { return };
    // Only touch the window to move it, or now and then so other topmost windows do not bury us.
    if raise || target != now.point() {
        unsafe { SetWindowPos(window, HWND_TOPMOST, target.x, target.y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); }
    }
}

/// The widget has landed on a screen with another scale.
pub(super) fn rescale(window: Handle, scale: f64) {
    if with(|app| app.face.theme.scale == scale) != Some(false) { return; }
    panel::close();
    with(|app| { app.face.theme = Theme::new(scale); app.morph = None; });
    set_bounds_to_size(window);
    invalidate(window);
}

pub(super) fn set_bounds(window: Handle, r: Rect) {
    unsafe { SetWindowPos(window, HWND_TOPMOST, r.x, r.y, r.w, r.h, SWP_NOACTIVATE); }
}

/// The taskbar on this screen. Windows gives the main screen one and, if asked to, each of the others.
fn taskbar(screen: Rect) -> Rect {
    // Tests must not depend on whether the real taskbar happens to be showing; logic.rs covers that.
    if cfg!(test) { return Rect::default(); }
    taskbars().into_iter().map(|window| (window, ui::window_rect(window)))
        .find(|&(window, _)| ui::monitor_of(window) == screen).map_or(Rect::default(), |(_, area)| area)
}

fn taskbars() -> Vec<Handle> {
    let mut found = Vec::new();
    for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
        let class = wide(class);
        let mut window = 0;
        loop {
            window = unsafe { FindWindowExW(0, window, class.as_ptr(), null()) };
            if window == 0 { break; }
            found.push(window);
        }
    }
    found
}

thread_local! { static TASKBARS: RefCell<Vec<Handle>> = const { RefCell::new(Vec::new()) }; }

/// Asks Windows to say when a taskbar moves or another app comes to the front, instead of looking all the time.
pub(super) fn hook_taskbar() {
    const FOREGROUND: u32 = 0x3;
    const MOVED: u32 = 0x800B;
    const SKIP_OWN: u32 = 0x2;
    unhook();
    let bars = taskbars();
    let mut hooks = vec![unsafe { SetWinEventHook(FOREGROUND, FOREGROUND, 0, on_event, 0, 0, SKIP_OWN) }];
    if let Some(&main) = bars.first() {
        let mut process = 0;
        let thread = unsafe { GetWindowThreadProcessId(main, &mut process) };
        hooks.push(unsafe { SetWinEventHook(MOVED, MOVED, 0, on_event, process, thread, SKIP_OWN) });
    }
    TASKBARS.with(|list| *list.borrow_mut() = bars);
    with(|app| app.hooks = hooks);
}

pub(super) fn unhook() {
    for hook in with(|app| std::mem::take(&mut app.hooks)).unwrap_or_default() { unsafe { UnhookWinEvent(hook); } }
}

unsafe extern "system" fn on_event(_: Handle, event: u32, window: Handle, object: i32, _: i32, _: u32, _: u32) {
    // Everything drawn on a taskbar reports its moves too; only the bar itself matters.
    let bar = object == 0 && TASKBARS.with(|list| list.borrow().contains(&window));
    if event == 0x3 || bar { reposition(false); }
}

/// Whether an app fills this whole screen, taskbar included.
fn fullscreen_app_active(screen: Rect) -> bool {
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
        !maximized && ui::window_rect(window).covers(&screen)
    }
}

/// A short message from the tray icon.
pub(crate) fn say(text: &str) {
    if let Some(window) = with(|app| app.window) { tray(window, 1, Some(text)); }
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

pub(super) fn reposition(raise: bool) {
    let busy = with(|app| {
        // A lost mouse-up must not leave the widget stuck in a drag.
        if unsafe { GetKeyState(1) } >= 0 { app.drag = None; }
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor); }
        // Never move from under the pointer, during a drag or mid-animation.
        app.hidden || app.drag.is_some() || app.morph.is_some() || ui::window_rect(app.window).contains(cursor.x, cursor.y)
    });
    if busy == Some(false) { place(raise); }
}
