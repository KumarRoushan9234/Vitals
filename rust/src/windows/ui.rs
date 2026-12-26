//! Colors, fonts and drawing shared by the widget and the panel.
use crate::logic::{Palette, Rect, Rgb};
pub use crate::logic::{ACCENT, HOT, WARM};
use crate::win::*;
use std::ptr::null;

pub const RIGHT: u32 = 0x2;
pub const CENTER: u32 = 0x1 | 0x4; // centred both ways
pub type Font = Handle;

pub const STARTUP_LABEL: &str = "Start with Windows";
pub const TASK_MANAGER_LABEL: &str = "Open Task Manager";
pub const ELLIPSIS: u32 = 0x8000;
const PLAIN: u32 = 0x20 | 0x800; // one line, "&" is just a character

pub struct Theme {
    pub scale: f64,
    pub small: Font,
    pub body: Font,
    pub strong: Font,
    palette: Palette,
}

impl std::ops::Deref for Theme {
    type Target = Palette;
    fn deref(&self) -> &Palette { &self.palette }
}

impl Theme {
    pub fn new(scale: f64) -> Theme {
        let font = |size: f64, face: &str| unsafe {
            CreateFontW(-((size * scale).round() as i32), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr())
        };
        Theme { scale, small: font(11.0, "Segoe UI"), body: font(12.0, "Segoe UI"), strong: font(12.0, "Segoe UI Semibold"),
                palette: Palette::new(light()) }
    }

    #[cfg(all(test, window_tests))]
    #[allow(dead_code)] // for the website's pictures
    pub fn pretend_light(&mut self, light: bool) { self.palette = Palette::new(light); }

    /// Follows the Windows light or dark setting.
    pub fn reload(&mut self) { self.palette = Palette::new(light()); }

    pub fn px(&self, logical: i32) -> i32 { (logical as f64 * self.scale).round() as i32 }
}

fn light() -> bool {
    reg_number(HKCU, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme") == Some(1)
}

impl Drop for Theme {
    fn drop(&mut self) { for font in [self.small, self.body, self.strong] { unsafe { DeleteObject(font); } } }
}

fn colorref(c: Rgb) -> u32 { c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16 }

fn raw(rect: Rect) -> RECT { RECT { left: rect.x, top: rect.y, right: rect.right(), bottom: rect.bottom() } }

/// A device context plus the few things Vitals draws with it. All positions are pixels.
pub struct Canvas { pub dc: Handle }

impl Canvas {
    pub fn fill(&self, rect: Rect, color: Rgb) {
        if rect.w <= 0 || rect.h <= 0 { return; }
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            FillRect(self.dc, &raw(rect), brush);
            DeleteObject(brush);
        }
    }

    /// Text placed in a box; the box is only used for alignment and ellipsis.
    pub fn text(&self, text: &str, font: Handle, color: Rgb, rect: Rect, format: u32) {
        let units: Vec<u16> = text.encode_utf16().collect();
        if units.is_empty() { return; }
        unsafe {
            SelectObject(self.dc, font);
            SetBkMode(self.dc, 1);
            SetTextColor(self.dc, colorref(color));
            let mut area = raw(rect);
            let clip = if format & ELLIPSIS == 0 { 0x100 } else { 0 };
            DrawTextW(self.dc, units.as_ptr(), units.len() as i32, &mut area, format | PLAIN | clip);
        }
    }
}

/// Draws off screen and copies the result in one go, so nothing flickers.
pub fn paint(window: Handle, w: i32, h: i32, draw: impl FnOnce(&Canvas)) {
    unsafe {
        let mut paint: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(window, &mut paint);
        with_bitmap(dc, w, h, |memory| {
            draw(&Canvas { dc: memory });
            BitBlt(dc, 0, 0, w, h, memory, 0, 0, 0x00CC_0020);
        });
        EndPaint(window, &paint);
    }
}

pub fn with_bitmap(like: Handle, w: i32, h: i32, work: impl FnOnce(Handle)) {
    unsafe {
        let memory = CreateCompatibleDC(like);
        let bitmap = CreateCompatibleBitmap(like, w, h);
        let old = SelectObject(memory, bitmap);
        work(memory);
        SelectObject(memory, old);
        DeleteObject(bitmap);
        DeleteDC(memory);
    }
}

pub fn round_corners(window: Handle) {
    let round = 2u32; // DWMWCP_ROUND; ignored before Windows 11
    unsafe { DwmSetWindowAttribute(window, 33, (&round as *const u32).cast(), 4); }
}

pub fn set_alpha(window: Handle, percent: i32) {
    // Stays just under 100: click-through only works on a layered window.
    unsafe { SetLayeredWindowAttributes(window, 0, (percent.clamp(0, 99) * 255 / 100) as u8, 0x2); }
}

/// Follows the Windows "Animation effects" setting.
pub fn animations_enabled() -> bool {
    let mut enabled = 1i32;
    unsafe { SystemParametersInfoW(0x1042, 0, (&mut enabled as *mut i32).cast(), 0); }
    enabled != 0
}

pub fn register_class(name: &str, proc: WndProc) {
    unsafe {
        let class_name = wide(name);
        let class = WNDCLASSEXW {
            size: std::mem::size_of::<WNDCLASSEXW>() as u32, style: 0, proc, class_extra: 0, window_extra: 0,
            instance: GetModuleHandleW(null()), icon: 0, cursor: LoadCursorW(0, 32512), background: 0,
            menu: null(), class_name: class_name.as_ptr(), small_icon: 0,
        };
        RegisterClassExW(&class); // fails harmlessly if already registered
    }
}

pub fn create_window(class: &str, ex_style: u32) -> Handle {
    unsafe {
        CreateWindowExW(ex_style, wide(class).as_ptr(), wide("Vitals").as_ptr(), WS_POPUP, 0, 0, 1, 1,
                        0, 0, GetModuleHandleW(null()), null())
    }
}

pub fn window_rect(window: Handle) -> Rect {
    let mut r = RECT::default();
    unsafe { GetWindowRect(window, &mut r); }
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// The monitor nearest a rectangle: its whole area and the area without the taskbar.
pub fn monitor(near: Rect) -> (Rect, Rect) { monitor_areas(unsafe { MonitorFromRect(&raw(near), 2) }) }

/// The whole area of the monitor a window belongs to.
pub fn monitor_of(window: Handle) -> Rect { monitor_areas(unsafe { MonitorFromWindow(window, 2) }).0 }

fn monitor_areas(monitor: Handle) -> (Rect, Rect) {
    let size = std::mem::size_of::<MONITORINFO>() as u32;
    let mut info = MONITORINFO { size, monitor: RECT::default(), work: RECT::default(), flags: 0 };
    unsafe { GetMonitorInfoW(monitor, &mut info); }
    let rect = |r: RECT| Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
    (rect(info.monitor), rect(info.work))
}

/// Mouse position carried in a message.
pub fn mouse(lparam: isize) -> (i32, i32) {
    ((lparam & 0xFFFF) as i16 as i32, (lparam >> 16 & 0xFFFF) as i16 as i32)
}
