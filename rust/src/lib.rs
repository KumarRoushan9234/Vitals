//! Vitals: a tiny always-on-top CPU, GPU and RAM widget.
// Some helpers exist only for the window tests, which the published source does not include.
#![cfg_attr(all(test, not(window_tests)), allow(dead_code))]
mod gpu;
pub mod logic;
mod panel;
pub mod sensors;
mod ui;
pub mod widget;
mod win;
