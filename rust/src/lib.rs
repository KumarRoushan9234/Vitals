//! Vitals: a tiny always-on-top hardware widget.
// Some helpers exist only for the window tests, which the published source does not include.
#![cfg_attr(all(test, not(window_tests)), allow(dead_code))]
// Shared by every system.
mod face;
pub mod logic;
mod popup;
pub mod reading;
mod update;

// Everything below has the same name and job on each system, and its own code.
#[cfg(windows)] #[path = "windows/gpu.rs"] mod gpu;
#[cfg(windows)] #[path = "windows/panel/mod.rs"] mod panel;
#[cfg(windows)] #[path = "windows/sensors.rs"] pub mod sensors;
#[cfg(windows)] #[path = "windows/ui.rs"] mod ui;
#[cfg(windows)] #[path = "windows/upgrade.rs"] mod upgrade;
#[cfg(windows)] #[path = "windows/widget/mod.rs"] pub mod widget;
#[cfg(windows)] #[path = "windows/win.rs"] mod win;

#[cfg(target_os = "linux")] #[path = "linux/gpu.rs"] mod gpu;
#[cfg(target_os = "linux")] #[path = "linux/screen.rs"] mod screen;
#[cfg(target_os = "linux")] #[path = "linux/sensors.rs"] pub mod sensors;
#[cfg(target_os = "linux")] #[path = "linux/ui.rs"] mod ui;
#[cfg(target_os = "linux")] #[path = "linux/upgrade.rs"] mod upgrade;
#[cfg(target_os = "linux")] #[path = "linux/wayland.rs"] mod wayland;
#[cfg(target_os = "linux")] #[path = "linux/widget.rs"] pub mod widget;
#[cfg(target_os = "linux")] #[path = "linux/x11.rs"] mod x11;
