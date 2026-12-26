//! What the app needs from a desktop. Wayland and X11 each provide it in their own way.
use crate::logic::Rect;
use std::os::fd::RawFd;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which { Widget, Popup }

/// Something the user or the desktop did. Positions are pixels from the window's top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Press(Which, i32, i32),
    Release(Which, i32, i32),
    RightClick(Which),
    Move(Which, i32, i32),
    Leave(Which),
    Dismiss,       // Escape, or a click outside the popup
    PopupLostFocus,
    ScreenChanged, // another size, scale or panel
    Closed,        // the desktop is going away
}

/// A finished picture: premultiplied blue, green, red, alpha.
pub struct Picture { pub w: i32, pub h: i32, pub pixels: Vec<u8> }

pub trait Screen {
    /// The part of the screen that panels leave free. `near` picks the screen, where there is a choice.
    fn area(&self, near: Option<Rect>) -> Rect;
    fn scale(&self) -> f64;
    /// Shows a window there, above everything else. With a grip, only that part of it takes the mouse.
    fn show(&mut self, which: Which, at: Rect, picture: Picture, grip: Option<Rect>);
    fn hide(&mut self, which: Which);
    /// Puts the widget back above windows that came later, where the desktop does not see to that itself.
    fn raise(&mut self) {}
    /// Sleeps until something happens, `other` has something to read, or the time comes.
    fn wait(&mut self, until: Instant, other: RawFd) -> Vec<Input>;
}

#[repr(C)] struct PollFd { fd: RawFd, events: i16, happened: i16 }

extern "C" { fn poll(list: *mut PollFd, count: u64, timeout_ms: i32) -> i32; }

/// Sleeps until either has something to read, or the time comes. Returns whether the first one does.
pub fn sleep_on(first: RawFd, second: RawFd, until: Instant) -> bool {
    const READABLE: i16 = 1;
    let mut list = [first, second].map(|fd| PollFd { fd, events: READABLE, happened: 0 });
    // Rounded up, so it never wakes a moment too early and spins.
    let ms = until.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000).min(60_000) as i32;
    unsafe { poll(list.as_mut_ptr(), 2, ms); }
    list[0].happened != 0
}
