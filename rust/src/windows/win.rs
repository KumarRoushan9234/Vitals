//! The Windows calls Vitals uses, declared by hand.
#![allow(non_snake_case, clippy::upper_case_acronyms)]
use std::ffi::c_void;

pub type Handle = isize; // HWND, HDC, HKEY and friends
pub type EventProc = unsafe extern "system" fn(Handle, u32, Handle, i32, i32, u32, u32);
pub type WndProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;

#[repr(C)] #[derive(Default, Clone, Copy)] pub struct RECT { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
#[repr(C)] #[derive(Default, Clone, Copy)] pub struct POINT { pub x: i32, pub y: i32 }
#[repr(C)] pub struct MSG { pub hwnd: Handle, pub message: u32, pub wparam: usize, pub lparam: isize, pub time: u32, pub pt: POINT }
#[repr(C)] pub struct PAINTSTRUCT { pub hdc: Handle, pub erase: i32, pub paint: RECT, pub restore: i32, pub update: i32, pub reserved: [u8; 32] }
#[repr(C)] pub struct WNDCLASSEXW {
    pub size: u32, pub style: u32, pub proc: WndProc, pub class_extra: i32, pub window_extra: i32, pub instance: Handle,
    pub icon: Handle, pub cursor: Handle, pub background: Handle, pub menu: *const u16, pub class_name: *const u16, pub small_icon: Handle,
}
#[repr(C)] pub struct MONITORINFO { pub size: u32, pub monitor: RECT, pub work: RECT, pub flags: u32 }
#[repr(C)] pub struct TRACKMOUSEEVENT { pub size: u32, pub flags: u32, pub window: Handle, pub hover_time: u32 }
#[repr(C)] pub struct NOTIFYICONDATAW {
    pub size: u32, pub window: Handle, pub id: u32, pub flags: u32, pub message: u32, pub icon: Handle, pub tip: [u16; 128],
    pub state: u32, pub state_mask: u32, pub info: [u16; 256], pub version: u32, pub info_title: [u16; 64], pub info_flags: u32,
    pub guid: [u8; 16], pub balloon_icon: Handle,
}
#[repr(C)] pub struct MEMORYSTATUSEX {
    pub length: u32, pub load: u32, pub total_phys: u64, pub avail_phys: u64, pub total_page: u64, pub avail_page: u64,
    pub total_virtual: u64, pub avail_virtual: u64, pub avail_extended: u64,
}
#[repr(C)] #[derive(Default)] pub struct SYSTEM_POWER_STATUS { pub plugged: u8, pub battery: u8, pub percent: u8, pub saver: u8, pub life: u32, pub full_life: u32 }
#[repr(C)] pub struct DISPLAY_DEVICEW { pub size: u32, pub name: [u16; 32], pub description: [u16; 128], pub flags: u32, pub id: [u16; 128], pub key: [u16; 128] }
#[repr(C)] pub struct PDH_VALUE { pub status: u32, pub number: f64 }
#[repr(C)] pub struct PDH_ITEM { pub name: *const u16, pub value: PDH_VALUE }

pub const WM_DESTROY: u32 = 0x0002; pub const WM_ACTIVATE: u32 = 0x0006; pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010; pub const WM_ERASEBKGND: u32 = 0x0014; pub const WM_SETTINGCHANGE: u32 = 0x001A;
pub const WM_QUIT: u32 = 0x0012; pub const WM_KEYDOWN: u32 = 0x0100; pub const WM_TIMER: u32 = 0x0113; pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201; pub const WM_LBUTTONUP: u32 = 0x0202; pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MOUSELEAVE: u32 = 0x02A3; pub const WM_DPICHANGED: u32 = 0x02E0; pub const WM_HOTKEY: u32 = 0x0312; pub const WM_APP: u32 = 0x8000;
pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_EX_TOPMOST: u32 = 0x8; pub const WS_EX_TRANSPARENT: u32 = 0x20; pub const WS_EX_TOOLWINDOW: u32 = 0x80;
pub const WS_EX_LAYERED: u32 = 0x8_0000; pub const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
pub const GWL_STYLE: i32 = -16; pub const GWL_EXSTYLE: i32 = -20;
pub const SWP_NOSIZE: u32 = 0x1; pub const SWP_NOMOVE: u32 = 0x2; pub const SWP_NOACTIVATE: u32 = 0x10;
pub const HWND_TOPMOST: Handle = -1;
pub const HKCU: Handle = 0x8000_0001u32 as i32 as isize; pub const HKLM: Handle = 0x8000_0002u32 as i32 as isize;

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassExW(class: *const WNDCLASSEXW) -> u16;
    pub fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32,
                           parent: Handle, menu: Handle, instance: Handle, param: *const c_void) -> Handle;
    pub fn DefWindowProcW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    pub fn DestroyWindow(window: Handle) -> i32;
    pub fn ShowWindow(window: Handle, command: i32) -> i32;
    #[cfg(test)]
    pub fn GetMessageW(message: *mut MSG, window: Handle, min: u32, max: u32) -> i32;
    pub fn TranslateMessage(message: *const MSG) -> i32;
    pub fn DispatchMessageW(message: *const MSG) -> isize;
    pub fn PostMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> i32;
    #[cfg(test)]
    pub fn SendMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    pub fn PostQuitMessage(code: i32);
    pub fn SetTimer(window: Handle, id: usize, ms: u32, callback: *const c_void) -> usize;
    pub fn KillTimer(window: Handle, id: usize) -> i32;
    pub fn BeginPaint(window: Handle, paint: *mut PAINTSTRUCT) -> Handle;
    pub fn EndPaint(window: Handle, paint: *const PAINTSTRUCT) -> i32;
    pub fn InvalidateRect(window: Handle, rect: *const RECT, erase: i32) -> i32;
    #[cfg(test)]
    pub fn GetDC(window: Handle) -> Handle;
    #[cfg(test)]
    pub fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    pub fn FillRect(dc: Handle, rect: *const RECT, brush: Handle) -> i32;
    pub fn DrawTextW(dc: Handle, text: *const u16, length: i32, rect: *mut RECT, format: u32) -> i32;
    pub fn SetWindowPos(window: Handle, after: Handle, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    pub fn GetWindowRect(window: Handle, rect: *mut RECT) -> i32;
    pub fn GetWindowLongPtrW(window: Handle, index: i32) -> isize;
    pub fn SetWindowLongPtrW(window: Handle, index: i32, value: isize) -> isize;
    pub fn SetLayeredWindowAttributes(window: Handle, key: u32, alpha: u8, flags: u32) -> i32;
    pub fn SetCapture(window: Handle) -> Handle;
    pub fn ReleaseCapture() -> i32;
    pub fn TrackMouseEvent(event: *mut TRACKMOUSEEVENT) -> i32;
    pub fn GetCursorPos(point: *mut POINT) -> i32;
    pub fn GetKeyState(key: i32) -> i16;
    pub fn SetForegroundWindow(window: Handle) -> i32;
    pub fn GetForegroundWindow() -> Handle;
    pub fn FindWindowExW(parent: Handle, after: Handle, class: *const u16, title: *const u16) -> Handle;
    pub fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    pub fn SetWinEventHook(first: u32, last: u32, module: Handle, callback: EventProc, process: u32, thread: u32, flags: u32) -> Handle;
    pub fn UnhookWinEvent(hook: Handle) -> i32;
    pub fn RegisterHotKey(window: Handle, id: i32, modifiers: u32, key: u32) -> i32;
    pub fn UnregisterHotKey(window: Handle, id: i32) -> i32;
    pub fn MsgWaitForMultipleObjects(count: u32, objects: *const Handle, all: i32, ms: u32, wake: u32) -> u32;
    pub fn PeekMessageW(message: *mut MSG, window: Handle, min: u32, max: u32, remove: u32) -> i32;
    pub fn SetProcessDpiAwarenessContext(context: Handle) -> i32;
    pub fn GetDpiForWindow(window: Handle) -> u32;
    pub fn GetClassNameW(window: Handle, name: *mut u16, capacity: i32) -> i32;
    pub fn IsZoomed(window: Handle) -> i32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn MonitorFromRect(rect: *const RECT, flags: u32) -> Handle;
    pub fn MonitorFromWindow(window: Handle, flags: u32) -> Handle;
    pub fn GetMonitorInfoW(monitor: Handle, info: *mut MONITORINFO) -> i32;
    pub fn LoadCursorW(instance: Handle, name: usize) -> Handle;
    pub fn LoadIconW(instance: Handle, name: usize) -> Handle;
    pub fn LoadImageW(instance: Handle, name: usize, kind: u32, w: i32, h: i32, flags: u32) -> Handle;
    pub fn RegisterWindowMessageW(name: *const u16) -> u32;
    pub fn EnumDisplayDevicesW(device: *const u16, index: u32, info: *mut DISPLAY_DEVICEW, flags: u32) -> i32;
    pub fn SystemParametersInfoW(action: u32, param: u32, value: *mut c_void, flags: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(dc: Handle) -> Handle;
    pub fn CreateCompatibleBitmap(dc: Handle, w: i32, h: i32) -> Handle;
    pub fn SelectObject(dc: Handle, object: Handle) -> Handle;
    pub fn DeleteObject(object: Handle) -> i32;
    pub fn DeleteDC(dc: Handle) -> i32;
    pub fn BitBlt(to: Handle, x: i32, y: i32, w: i32, h: i32, from: Handle, sx: i32, sy: i32, op: u32) -> i32;
    #[cfg(test)]
    pub fn GetPixel(dc: Handle, x: i32, y: i32) -> u32;
    pub fn CreateSolidBrush(color: u32) -> Handle;
    pub fn CreateFontW(height: i32, width: i32, escapement: i32, orientation: i32, weight: i32, italic: u32, underline: u32,
                       strike: u32, charset: u32, out: u32, clip: u32, quality: u32, pitch: u32, face: *const u16) -> Handle;
    pub fn SetTextColor(dc: Handle, color: u32) -> u32;
    pub fn SetBkMode(dc: Handle, mode: i32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> Handle;
    pub fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    pub fn GlobalMemoryStatusEx(status: *mut MEMORYSTATUSEX) -> i32;
    pub fn GetTickCount64() -> u64;
    pub fn GetActiveProcessorCount(group: u16) -> u32;
    pub fn CreateMutexW(security: *const c_void, owned: i32, name: *const u16) -> Handle;
    pub fn GetLastError() -> u32;
    pub fn CreateEventW(security: *const c_void, manual: i32, set: i32, name: *const u16) -> Handle;
    pub fn SetEvent(event: Handle) -> i32;
    pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    pub fn CloseHandle(handle: Handle) -> i32;
    pub fn QueryFullProcessImageNameW(process: Handle, flags: u32, name: *mut u16, length: *mut u32) -> i32;
    pub fn TerminateProcess(process: Handle, code: u32) -> i32;
    pub fn GetSystemPowerStatus(status: *mut SYSTEM_POWER_STATUS) -> i32;
    pub fn GetWindowsDirectoryW(buffer: *mut u16, length: u32) -> u32;
    pub fn GetSystemDirectoryW(buffer: *mut u16, length: u32) -> u32;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegGetValueW(key: Handle, path: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, size: *mut u32) -> i32;
    pub fn RegSetKeyValueW(key: Handle, path: *const u16, name: *const u16, kind: u32, data: *const c_void, size: u32) -> i32;
    pub fn RegDeleteKeyValueW(key: Handle, path: *const u16, name: *const u16) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(message: u32, data: *const NOTIFYICONDATAW) -> i32;
    pub fn ShellExecuteW(window: Handle, verb: *const u16, file: *const u16, args: *const u16, dir: *const u16, show: i32) -> Handle;
}

#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmSetWindowAttribute(window: Handle, attribute: u32, value: *const c_void, size: u32) -> i32;
}

#[link(name = "version")]
extern "system" {
    pub fn GetFileVersionInfoSizeW(file: *const u16, ignored: *mut u32) -> u32;
    pub fn GetFileVersionInfoW(file: *const u16, ignored: u32, size: u32, data: *mut c_void) -> i32;
    pub fn VerQueryValueW(block: *const c_void, path: *const u16, value: *mut *const c_void, length: *mut u32) -> i32;
}

#[link(name = "pdh")]
extern "system" {
    pub fn PdhOpenQueryW(source: *const u16, user: usize, query: *mut Handle) -> u32;
    pub fn PdhAddEnglishCounterW(query: Handle, path: *const u16, user: usize, counter: *mut Handle) -> u32;
    pub fn PdhCollectQueryData(query: Handle) -> u32;
    pub fn PdhGetFormattedCounterValue(counter: Handle, format: u32, kind: *mut u32, value: *mut PDH_VALUE) -> u32;
    pub fn PdhGetFormattedCounterArrayW(counter: Handle, format: u32, bytes: *mut u32, count: *mut u32, items: *mut c_void) -> u32;
    pub fn PdhCloseQuery(query: Handle) -> u32;
}

#[link(name = "iphlpapi")]
extern "system" {
    pub fn GetIfTable2(table: *mut *mut c_void) -> u32;
    pub fn FreeMibTable(table: *mut c_void);
}

#[link(name = "ntdll")]
extern "system" {
    pub fn NtQuerySystemInformation(class: i32, buffer: *mut c_void, length: u32, needed: *mut u32) -> i32;
}

/// A null-terminated UTF-16 copy for Windows.
pub fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() }

/// The text before the first null.
pub fn narrow(buffer: &[u16]) -> String {
    String::from_utf16_lossy(&buffer[..buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len())])
}

pub fn reg_string(root: Handle, path: &str, name: &str) -> Option<String> {
    let mut buffer = [0u16; 512];
    let mut size = 1024u32;
    let status = unsafe {
        RegGetValueW(root, wide(path).as_ptr(), wide(name).as_ptr(), 0x2, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size)
    };
    (status == 0).then(|| narrow(&buffer))
}

pub fn reg_number(root: Handle, path: &str, name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    let status = unsafe {
        RegGetValueW(root, wide(path).as_ptr(), wide(name).as_ptr(), 0x10, std::ptr::null_mut(), (&mut value as *mut u32).cast(), &mut size)
    };
    (status == 0).then_some(value)
}
