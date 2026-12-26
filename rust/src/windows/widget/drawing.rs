//! Moves the widget's animations along.
use super::*;
use crate::face::FRAME_MS;

pub(super) fn frame() {
    let Some((window, step, next)) = with(|app| {
        let mut step = None;
        if let Some((start, from, to)) = app.morph {
            let done = (start.elapsed().as_secs_f64() * 1000.0 / MORPH_MS).min(1.0);
            let mix = |a: i32, b: i32| logic::glide(a as f64, b as f64, done).round() as i32;
            let now = Rect::new(mix(from.x, to.x), mix(from.y, to.y), mix(from.w, to.w), mix(from.h, to.h));
            step = Some((now, done >= 1.0));
            if done >= 1.0 { app.morph = None; }
        }
        let next = app.face.next_frame();
        (app.window, step, if app.morph.is_some() { Some(FRAME_MS) } else { next })
    }) else { return };
    if let Some((bounds, done)) = step {
        set_bounds(window, bounds);
        if done { place(true); }
    }
    invalidate(window);
    unsafe {
        match next {
            Some(interval) => { SetTimer(window, FRAME, interval, null()); }
            None => { KillTimer(window, FRAME); }
        }
    }
}
