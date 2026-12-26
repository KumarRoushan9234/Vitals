//! What the widget looks like and how it moves. The same on every system: only `ui::Canvas` differs.
use crate::logic::{self, Rect, Settings};
use crate::reading::{Cell, History, Metric, Reading, METRICS};
use crate::ui::{self, Canvas, Theme, ACCENT, HOT, WARM};
use std::time::Instant;

// Logical pixels. A cell is one reading; the button column holds minimise and close.
const CELL_W: i32 = 74;
const CELL_H: i32 = 36;
const BUTTON_W: i32 = 16;
const MINI_W: i32 = 26;
const MINI_RATE_W: i32 = 34; // a network rate has a letter after it
const MINI_H: i32 = 20;
const MINI_GRIP: i32 = 12; // extra length of the mini widget while it is click-through
const GLIDE_MS: f64 = 300.0;
pub const FRAME_MS: u32 = 33;
pub const PULSE_MS: u32 = 100;

pub struct Face {
    pub theme: Theme,
    pub settings: Settings,
    pub reading: Reading,
    pub history: History,
    pub hovered: bool,
    pub moving: bool, // false while nobody can see it: readings then snap into place
    shown: Vec<Cell>,
    level_from: [f64; METRICS],
    level_to: [f64; METRICS],
    heat_from: [f64; METRICS],
    heat_to: [f64; METRICS],
    glide: Option<Instant>,
    started: Instant,
}

impl Face {
    pub fn new(theme: Theme, settings: Settings) -> Face {
        Face {
            theme, settings, reading: Reading::default(), history: History::default(), hovered: false, moving: false,
            shown: Vec::new(), level_from: [0.0; METRICS], level_to: [0.0; METRICS], heat_from: [0.0; METRICS],
            heat_to: [0.0; METRICS], glide: None, started: Instant::now(),
        }
    }

    fn cell_width(&self, metric: Metric) -> i32 {
        match (self.settings.mini, metric) {
            (false, _) => CELL_W,
            (true, Metric::Network) => MINI_RATE_W,
            (true, _) => MINI_W,
        }
    }

    fn cell_height(&self) -> i32 { if self.settings.mini { MINI_H } else { CELL_H } }

    fn logical_size(&self) -> (i32, i32) {
        let show = self.settings.show;
        let grip = if self.settings.click_through { MINI_GRIP } else { 0 };
        let widths = || show.iter().map(|m| self.cell_width(m));
        let tall = show.len() as i32 * self.cell_height();
        match (self.settings.mini, self.settings.vertical) {
            (true, true) => (widths().max().unwrap_or(MINI_W), tall + grip),
            (true, false) => (widths().sum::<i32>() + grip, MINI_H),
            (false, true) => (CELL_W + 8 + BUTTON_W, tall),
            (false, false) => (widths().sum::<i32>() + 8 + BUTTON_W, CELL_H),
        }
    }

    pub fn size(&self) -> (i32, i32) {
        let (w, h) = self.logical_size();
        (self.theme.px(w), self.theme.px(h))
    }

    pub fn close_area(&self) -> Rect {
        if self.settings.mini || self.settings.click_through { return Rect::default(); }
        let height = if self.settings.vertical { 16 } else { CELL_H / 2 };
        let t = &self.theme;
        Rect::new(t.px(self.logical_size().0 - BUTTON_W), 0, t.px(BUTTON_W), t.px(height))
    }

    pub fn minimise_area(&self) -> Rect {
        let close = self.close_area();
        Rect { y: close.bottom(), ..close }
    }

    /// The one spot that still takes the mouse while click-through; a click there opens the popup.
    pub fn grip_area(&self) -> Rect {
        if !self.settings.click_through { return Rect::default(); }
        let t = &self.theme;
        let (w, h) = self.logical_size();
        match (self.settings.mini, self.settings.vertical) {
            (true, true) => Rect::new(0, t.px(h - MINI_GRIP), t.px(w), t.px(MINI_GRIP)),
            (true, false) => Rect::new(t.px(w - MINI_GRIP), 0, t.px(MINI_GRIP), t.px(h)),
            (false, _) => Rect::new(t.px(w - BUTTON_W), 0, t.px(BUTTON_W), t.px(h)),
        }
    }

    fn progress(&self) -> f64 {
        self.glide.map_or(1.0, |start| start.elapsed().as_secs_f64() * 1000.0 / GLIDE_MS)
    }

    fn pulsing(&self) -> bool {
        ui::animations_enabled() && self.settings.show.iter().any(|m| self.heat_to[m as usize] >= logic::PULSE_FROM)
    }

    /// How long until the next frame, or None when everything has settled.
    pub fn next_frame(&mut self) -> Option<u32> {
        if self.progress() >= 1.0 { self.glide = None; }
        // Nothing moving: keep ticking slowly only while something is hot enough to pulse.
        if self.glide.is_some() { Some(FRAME_MS) } else { (self.moving && self.pulsing()).then_some(PULSE_MS) }
    }

    pub fn stop(&mut self) { self.glide = None; }
    #[cfg(all(test, windows, window_tests))]
    pub fn gliding(&self) -> bool { self.glide.is_some() }

    /// Takes a new reading. Returns whether to repaint, and the frame interval if something should move.
    pub fn show(&mut self, reading: Reading) -> (bool, Option<u32>) {
        self.reading = reading;
        self.history.push(&reading);
        self.refresh()
    }

    /// Points the bars and heat at the current reading; small changes snap, bigger ones glide.
    pub fn refresh(&mut self) -> (bool, Option<u32>) {
        let next: Vec<Cell> = self.settings.show.iter().map(|m| self.reading.cell(m)).collect();
        if next == self.shown { return (false, None); }
        let progress = self.progress();
        let mut change: f64 = 0.0;
        for (metric, cell) in self.settings.show.iter().zip(&next) {
            let i = metric as usize;
            self.level_from[i] = logic::glide(self.level_from[i], self.level_to[i], progress);
            self.heat_from[i] = logic::glide(self.heat_from[i], self.heat_to[i], progress);
            change = change.max((cell.level - self.level_from[i]).abs()).max((cell.heat - self.heat_from[i]).abs());
            (self.level_to[i], self.heat_to[i]) = (cell.level, cell.heat);
        }
        self.shown = next;
        self.glide = (self.moving && ui::animations_enabled() && change >= 0.03).then(Instant::now);
        (true, self.next_frame())
    }

    pub fn draw(&self, canvas: &Canvas) {
        let t = &self.theme;
        let (w, h) = self.size();
        canvas.fill(Rect::new(0, 0, w, h), t.back);
        let (mut x, mut y) = (0, 0);
        for metric in self.settings.show.iter() {
            self.draw_cell(canvas, metric, x, y);
            if self.settings.vertical { y += self.cell_height(); } else { x += self.cell_width(metric); }
        }
        if self.settings.click_through { canvas.text("⋯", t.strong, t.dim, self.grip_area(), ui::CENTER); }
        if !self.hovered || self.settings.mini || self.settings.click_through { return; }
        for (area, symbol) in [(self.close_area(), "✕"), (self.minimise_area(), "–")] {
            canvas.text(symbol, t.small, t.dim, Rect { x: area.x + t.px(4), y: area.y + t.px(1), ..area }, 0);
        }
    }

    fn draw_cell(&self, canvas: &Canvas, metric: Metric, x: i32, y: i32) {
        let t = &self.theme;
        let (mini, vertical) = (self.settings.mini, self.settings.vertical);
        let left = if mini || vertical { x } else { x + 4 };
        // Standing up, every cell is as wide as the widget has room for.
        let width = match (mini, vertical) {
            (true, true) => self.logical_size().0,
            (false, true) => CELL_W + 8,
            _ => self.cell_width(metric),
        };
        let index = metric as usize;
        let reading = self.reading.cell(metric);
        let level = logic::glide(self.level_from[index], self.level_to[index], self.progress());
        let heat = logic::glide(self.heat_from[index], self.heat_to[index], self.progress());
        let beat = if heat >= logic::PULSE_FROM && ui::animations_enabled() {
            0.8 + 0.2 * (self.started.elapsed().as_secs_f64() * 4.0).sin()
        } else {
            1.0
        };

        // The hotter it gets, the darker and redder the cell.
        let cell = Rect::new(t.px(left), t.px(y), t.px(width), t.px(self.cell_height()));
        canvas.fill(cell, logic::mix(t.back, t.heat_back, heat * beat));
        let length = ((cell.w - t.px(4)) as f64 * level).round() as i32;
        canvas.fill(Rect::new(cell.x + t.px(2), cell.bottom() - t.px(2), length, t.px(2)), heat_color(heat));

        let text = logic::mix(t.text, t.hot_text, heat);
        if mini { return canvas.text(&reading.mini, t.strong, text, cell, ui::CENTER); }
        let x = left + 4; // the value column starts 24 further right
        let at = |x: i32, y: i32| Rect::new(t.px(x), t.px(y), t.px(50), t.px(16));
        canvas.text(metric.label(), t.small, logic::mix(t.dim, t.hot_text, heat), at(x, y + 3), 0);
        canvas.text(&reading.top, t.strong, text, at(x + 24, y + 2), 0);
        canvas.text(&reading.bottom, t.strong, text, at(x + 24, y + 17), 0);
    }
}

pub fn heat_color(heat: f64) -> logic::Rgb {
    if heat < 0.5 { logic::mix(ACCENT, WARM, heat * 2.0) } else { logic::mix(WARM, HOT, heat * 2.0 - 1.0) }
}
