//! What the widget looks like: its sizes, cells and animation.
use super::*;

pub(super) fn percent(value: Option<i32>) -> String { value.map_or("—".into(), |v| format!("{v}%")) }
fn degrees(value: Option<i32>) -> String { value.map_or("—".into(), |v| format!("{v}°C")) }
fn speed(r: &Reading) -> String { r.cpu_ghz.map_or("—".into(), |v| format!("{v:.1} GHz")) }
fn used(r: &Reading) -> String { r.ram_used_gb.map_or("—".into(), |v| format!("{v:.1} GB")) }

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
        if app.progress() >= 1.0 { app.glide = None; }
        // Nothing moving: keep ticking slowly only while something is hot enough to pulse.
        let moving = app.morph.is_some() || app.glide.is_some();
        let next = if moving { Some(33) } else { app.pulsing().then_some(100) };
        (app.window, step, next)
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

impl App {
    pub(super) fn logical_size(&self) -> (i32, i32) {
        let grip = if self.settings.click_through { MINI_GRIP } else { 0 };
        match (self.settings.mini, self.settings.vertical) {
            (true, true) => (MINI_W, 3 * MINI_H + grip),
            (true, false) => (3 * MINI_W + grip, MINI_H),
            (false, true) => (CELL_W + 8 + BUTTON_W, 3 * CELL_H),
            (false, false) => (3 * CELL_W + 8 + BUTTON_W, CELL_H),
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
            (true, true) => Rect::new(0, t.px(3 * MINI_H), t.px(MINI_W), t.px(MINI_GRIP)),
            (true, false) => Rect::new(t.px(3 * MINI_W), 0, t.px(MINI_GRIP), t.px(MINI_H)),
            (false, _) => Rect::new(t.px(w - BUTTON_W), 0, t.px(BUTTON_W), t.px(h)),
        }
    }

    pub(super) fn progress(&self) -> f64 {
        self.glide.map_or(1.0, |start| start.elapsed().as_secs_f64() * 1000.0 / GLIDE_MS)
    }

    pub(super) fn pulsing(&self) -> bool {
        ui::animations_enabled() && self.heat_to.iter().any(|&h| h >= logic::PULSE_FROM)
    }

    /// Takes a new reading. Returns whether to repaint, and the frame interval if something should move.
    pub(super) fn show(&mut self, reading: Reading) -> (bool, Option<u32>) {
        self.reading = reading;
        let next = [percent(reading.cpu_percent), speed(&reading), percent(reading.gpu_percent),
                    degrees(reading.gpu_temp), percent(reading.ram_percent), used(&reading)].join("|");
        if next == self.shown { return (false, None); }
        self.shown = next;

        // Point the level bars and heat at the new reading; small changes snap, bigger ones glide.
        let load = [reading.cpu_percent, reading.gpu_percent, reading.ram_percent];
        let heat = [logic::heat(load[0], 50, None), logic::heat(load[1], 50, reading.gpu_temp),
                    logic::heat(load[2], 60, None)];
        let progress = self.progress();
        let mut change: f64 = 0.0;
        for i in 0..3 {
            let level = load[i].unwrap_or(0) as f64 / 100.0;
            self.level_from[i] = logic::glide(self.level_from[i], self.level_to[i], progress);
            self.heat_from[i] = logic::glide(self.heat_from[i], self.heat_to[i], progress);
            change = change.max((level - self.level_from[i]).abs()).max((heat[i] - self.heat_from[i]).abs());
            self.level_to[i] = level;
            self.heat_to[i] = heat[i];
        }
        self.glide = None;
        if !self.visible || self.hidden || !ui::animations_enabled() { return (true, None); }
        if change >= 0.03 {
            self.glide = Some(Instant::now());
            (true, Some(33))
        } else {
            (true, self.pulsing().then_some(100))
        }
    }

    #[cfg(test)]
    pub fn pretend_visible(&mut self) { self.visible = true; }

    #[cfg(test)]
    pub fn is_still(&self) -> bool { self.glide.is_none() && self.morph.is_none() }

    pub fn draw(&self, canvas: &Canvas) {
        let t = &self.theme;
        let (w, h) = self.size();
        canvas.fill(Rect::new(0, 0, w, h), t.back);
        let r = &self.reading;
        self.draw_cell(canvas, 0, "CPU", &percent(r.cpu_percent), &speed(r));
        self.draw_cell(canvas, 1, "GPU", &percent(r.gpu_percent), &degrees(r.gpu_temp));
        self.draw_cell(canvas, 2, "RAM", &percent(r.ram_percent), &used(r));
        if self.settings.click_through { canvas.text("⋯", t.strong, t.dim, self.grip_area(), ui::CENTER); }
        if !self.hovered || self.settings.mini || self.settings.click_through { return; }
        for (area, symbol) in [(self.close_area(), "✕"), (self.minimise_area(), "–")] {
            canvas.text(symbol, t.small, t.dim, Rect { x: area.x + t.px(4), y: area.y + t.px(1), ..area }, 0);
        }
    }

    pub(super) fn draw_cell(&self, canvas: &Canvas, index: usize, label: &str, top: &str, bottom: &str) {
        let t = &self.theme;
        let (mini, vertical) = (self.settings.mini, self.settings.vertical);
        let (width, height) = if mini { (MINI_W, MINI_H) } else { (CELL_W, CELL_H) };
        let left = if vertical { 0 } else { index as i32 * width + if mini { 0 } else { 4 } };
        let y = if vertical { index as i32 * height } else { 0 };
        let level = logic::glide(self.level_from[index], self.level_to[index], self.progress());
        let heat = logic::glide(self.heat_from[index], self.heat_to[index], self.progress());
        let beat = if heat >= logic::PULSE_FROM && ui::animations_enabled() {
            0.8 + 0.2 * (unsafe { GetTickCount64() } as f64 / 250.0).sin()
        } else {
            1.0
        };

        // The hotter it gets, the darker and redder the cell.
        let extra = if vertical && !mini { 8 } else { 0 };
        let cell = Rect::new(t.px(left), t.px(y), t.px(width + extra), t.px(height));
        canvas.fill(cell, logic::mix(t.back, t.heat_back, heat * beat));
        let bar = if heat < 0.5 { logic::mix(ACCENT, WARM, heat * 2.0) } else { logic::mix(WARM, HOT, heat * 2.0 - 1.0) };
        let length = ((cell.w - t.px(4)) as f64 * level).round() as i32;
        canvas.fill(Rect::new(cell.x + t.px(2), cell.bottom() - t.px(2), length, t.px(2)), bar);

        let text = logic::mix(t.text, t.hot_text, heat);
        if mini {
            canvas.text(top.trim_end_matches('%'), t.strong, text, cell, ui::CENTER);
            return;
        }
        let x = left + 4; // the value column starts 24 further right
        let at = |x: i32, y: i32| Rect::new(t.px(x), t.px(y), t.px(50), t.px(16));
        canvas.text(label, t.small, logic::mix(t.dim, t.hot_text, heat), at(x, y + 3), 0);
        canvas.text(top, t.strong, text, at(x + 24, y + 2), 0);
        canvas.text(bottom, t.strong, text, at(x + 24, y + 17), 0);
    }
}
