//! Colors, fonts and drawing. Everything is drawn into plain memory and handed to the screen in one go.
use crate::logic::{self, Palette, Rect, Rgb};
pub use crate::logic::{ACCENT, HOT, WARM};
use ab_glyph::{Font as _, FontVec, PxScale, ScaleFont};
use std::cell::RefCell;
use std::collections::HashMap;
use std::process::Command;
use std::rc::Rc;
use std::sync::OnceLock;

pub const STARTUP_LABEL: &str = "Start when I log in";
pub const TASK_MANAGER_LABEL: &str = "Open system monitor";
pub const RIGHT: u32 = 0x1;
pub const CENTER: u32 = 0x2; // centred both ways
pub const ELLIPSIS: u32 = 0x4;
const RADIUS: f64 = 8.0;
// Where a line of text sits in its box, in parts of the letter size. These are Segoe UI's, which the layout
// was made for, so every font lands in the same place.
const ASCENT: f32 = 1.08;
const LINE: f32 = 1.33;
const DIGIT: f32 = 0.56; // how wide a number may be. Wider fonts are drawn a little smaller, so every reading fits.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font { Small, Body, Strong }

struct Glyph { left: i32, top: i32, width: i32, coverage: Vec<u8>, advance: f32 }

struct Letters {
    scale: f64,
    regular: Option<FontVec>,
    strong: Option<FontVec>,
    spare: RefCell<HashMap<char, Option<Rc<FontVec>>>>, // for characters the fonts above lack
    drawn: RefCell<HashMap<(char, Font), Rc<Glyph>>>,
}

pub struct Theme {
    pub scale: f64,
    pub small: Font,
    pub body: Font,
    pub strong: Font,
    palette: Palette,
    letters: Rc<Letters>,
}

impl std::ops::Deref for Theme {
    type Target = Palette;
    fn deref(&self) -> &Palette { &self.palette }
}

impl Theme {
    pub fn new(scale: f64) -> Theme {
        let letters = Letters {
            scale, regular: find_font("sans-serif:weight=80"), strong: find_font("sans-serif:weight=180"),
            spare: RefCell::default(), drawn: RefCell::default(),
        };
        Theme { scale, small: Font::Small, body: Font::Body, strong: Font::Strong, palette: Palette::new(light()), letters: Rc::new(letters) }
    }

    /// Follows the desktop's light or dark setting.
    pub fn reload(&mut self) { self.palette = Palette::new(light()); }

    pub fn px(&self, logical: i32) -> i32 { (logical as f64 * self.scale).round() as i32 }

    pub fn canvas(&self, w: i32, h: i32) -> Canvas {
        Canvas { w, h, pixels: RefCell::new(vec![Rgb(0, 0, 0); (w * h) as usize]), letters: self.letters.clone() }
    }
}

// Asks fontconfig, which every desktop has, for the user's own choice of font.
fn find_font(pattern: &str) -> Option<FontVec> {
    let found = Command::new("fc-match").args(["-f", "%{index}\n%{file}", pattern]).output().ok()?;
    let text = String::from_utf8(found.stdout).ok()?;
    let (index, file) = text.split_once('\n')?;
    // The high half of the index names a style inside a variable font.
    FontVec::try_from_vec_and_index(std::fs::read(file).ok()?, index.parse::<u32>().unwrap_or(0) & 0xFFFF).ok()
}

impl Letters {
    fn size(&self, font: Font) -> f32 { ((if font == Font::Small { 11.0 } else { 12.0 }) * self.scale).round() as f32 }

    fn glyph(&self, letter: char, font: Font) -> Rc<Glyph> {
        if let Some(glyph) = self.drawn.borrow().get(&(letter, font)) { return glyph.clone(); }
        let own = if font == Font::Strong { self.strong.as_ref().or(self.regular.as_ref()) } else { self.regular.as_ref() };
        let glyph = Rc::new(match own.filter(|f| f.glyph_id(letter).0 != 0) {
            Some(face) => draw_glyph(face, letter, self.size(font)),
            None => {
                let spare = self.spare.borrow_mut().entry(letter)
                    .or_insert_with(|| find_font(&format!("sans-serif:charset={:x}", letter as u32)).map(Rc::new)).clone();
                spare.map_or(Glyph { left: 0, top: 0, width: 0, coverage: Vec::new(), advance: self.size(font) / 3.0 },
                             |face| draw_glyph(&face, letter, self.size(font)))
            }
        });
        self.drawn.borrow_mut().insert((letter, font), glyph.clone());
        glyph
    }
}

fn draw_glyph(face: &FontVec, letter: char, size: f32) -> Glyph {
    let em = |size: f32| face.pt_to_px_scale(size * 0.75).unwrap_or(PxScale::from(size)); // `size` is the height of an em
    let digit = face.as_scaled(em(size)).h_advance(face.glyph_id('0')) / size;
    let scale = em(if digit > DIGIT { size * DIGIT / digit } else { size });
    let id = face.glyph_id(letter);
    let advance = face.as_scaled(scale).h_advance(id);
    let Some(outline) = face.outline_glyph(id.with_scale(scale)) else {
        return Glyph { left: 0, top: 0, width: 0, coverage: Vec::new(), advance };
    };
    let bounds = outline.px_bounds();
    let (width, height) = (bounds.width().ceil() as usize, bounds.height().ceil() as usize);
    let mut coverage = vec![0u8; width * height];
    outline.draw(|x, y, amount| {
        if let Some(pixel) = coverage.get_mut(y as usize * width + x as usize) { *pixel = (amount.clamp(0.0, 1.0) * 255.0) as u8; }
    });
    Glyph { left: bounds.min.x.floor() as i32, top: bounds.min.y.floor() as i32, width: width as i32, coverage, advance }
}

/// A picture in memory plus the few things Vitals draws on it. All positions are pixels.
pub struct Canvas { pub w: i32, pub h: i32, pixels: RefCell<Vec<Rgb>>, letters: Rc<Letters> }

impl Canvas {
    pub fn fill(&self, rect: Rect, color: Rgb) {
        let mut pixels = self.pixels.borrow_mut();
        let (left, right) = (rect.x.clamp(0, self.w) as usize, rect.right().clamp(0, self.w) as usize);
        for y in rect.y.max(0)..rect.bottom().min(self.h) {
            let row = y as usize * self.w as usize;
            if left < right { pixels[row + left..row + right].fill(color); }
        }
    }

    fn width(&self, text: &str, font: Font) -> f32 { text.chars().map(|c| self.letters.glyph(c, font).advance).sum() }

    /// Text placed in a box; it is cut off at the box's sides only when it asks for an ellipsis.
    pub fn text(&self, text: &str, font: Font, color: Rgb, rect: Rect, format: u32) {
        let mut text = text.to_string();
        if format & ELLIPSIS != 0 && self.width(&text, font) > rect.w as f32 {
            while !text.is_empty() && self.width(&text, font) + self.width("…", font) > rect.w as f32 { text.pop(); }
            text = format!("{}…", text.trim_end());
        }
        let size = self.letters.size(font);
        let free = rect.w as f32 - self.width(&text, font);
        let mut x = rect.x as f32 + if format & RIGHT != 0 { free } else if format & CENTER != 0 { free / 2.0 } else { 0.0 };
        let top = if format & CENTER != 0 { rect.y as f32 + (rect.h as f32 - size * LINE) / 2.0 } else { rect.y as f32 };
        let baseline = (top + size * ASCENT).round() as i32;
        let mut pixels = self.pixels.borrow_mut();
        for letter in text.chars() {
            let glyph = self.letters.glyph(letter, font);
            let left = x.round() as i32 + glyph.left;
            for (i, &amount) in glyph.coverage.iter().enumerate() {
                let (px, py) = (left + i as i32 % glyph.width, baseline + glyph.top + i as i32 / glyph.width);
                if amount == 0 || px < 0 || py < 0 || px >= self.w || py >= self.h { continue; }
                let pixel = &mut pixels[(py * self.w + px) as usize];
                *pixel = logic::mix(*pixel, color, amount as f64 / 255.0);
            }
            x += glyph.advance;
        }
    }

    /// The finished picture as Wayland and X11 both want it: blue, green, red, alpha, with the colors already
    /// multiplied by the alpha. The corners are rounded off.
    pub fn finish(self, opacity: i32) -> Vec<u8> {
        let radius = (RADIUS * self.letters.scale).min(self.w.min(self.h) as f64 / 2.0);
        let (w, h) = (self.w as f64, self.h as f64);
        let mut bytes = Vec::with_capacity(self.pixels.borrow().len() * 4);
        for (i, color) in self.pixels.borrow().iter().enumerate() {
            let (x, y) = ((i as i32 % self.w) as f64 + 0.5, (i as i32 / self.w) as f64 + 0.5);
            // How far into a corner this pixel is; zero along the straight edges.
            let (dx, dy) = ((radius - x).max(x - (w - radius)).max(0.0), (radius - y).max(y - (h - radius)).max(0.0));
            let inside = if dx > 0.0 && dy > 0.0 { (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0) } else { 1.0 };
            let alpha = inside * opacity.clamp(0, 100) as f64 / 100.0;
            for part in [color.2, color.1, color.0] { bytes.push((part as f64 * alpha).round() as u8); }
            bytes.push((alpha * 255.0).round() as u8);
        }
        bytes
    }
}

fn gsettings(key: &str) -> Option<String> {
    let output = Command::new("gsettings").args(["get", "org.gnome.desktop.interface", key]).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().trim_matches('\'').to_string())
}

fn light() -> bool {
    if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| desktop.contains("KDE")) {
        let colors = std::fs::read_to_string(config_folder().join("kdeglobals")).unwrap_or_default();
        return !colors.lines().any(|line| line.starts_with("ColorScheme=") && line.contains("Dark"));
    }
    gsettings("color-scheme").is_some_and(|scheme| scheme != "prefer-dark")
}

/// Follows the desktop's animation setting.
pub fn animations_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| gsettings("enable-animations").is_none_or(|value| value != "false"))
}

pub fn config_folder() -> std::path::PathBuf {
    let home = || std::env::home_dir().unwrap_or_default().join(".config");
    std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(home)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(picture: &[u8], w: i32, x: i32, y: i32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        picture[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn corners_are_round_and_opacity_is_multiplied_in() {
        let canvas = Theme::new(1.0).canvas(60, 40);
        canvas.fill(Rect::new(-10, -10, 500, 500), Rgb(200, 100, 50));
        let picture = canvas.finish(50);
        assert_eq!(at(&picture, 60, 0, 0), [0; 4], "nothing in the corner");
        assert_eq!(at(&picture, 60, 30, 20), [25, 50, 100, 128]);
        assert_eq!(at(&picture, 60, 30, 0)[3], 128, "straight edges are whole");
    }

    #[test]
    fn text_lands_in_its_box() {
        let theme = Theme::new(2.0);
        if theme.letters.regular.is_none() { return; } // no fonts on this machine
        let ink = |text: &str, format| {
            let canvas = theme.canvas(400, 60);
            canvas.text(text, Font::Body, Rgb(255, 255, 255), Rect::new(100, 10, 200, 40), format);
            let picture = canvas.finish(100);
            let columns: Vec<i32> = (0..400).filter(|&x| (12..48).any(|y| at(&picture, 400, x, y)[0] > 60)).collect();
            (*columns.first().unwrap(), *columns.last().unwrap())
        };
        let (left, _) = ink("Hello", 0);
        assert!((98..106).contains(&left), "starts at the left: {left}");
        let (_, right) = ink("Hello", RIGHT);
        assert!((294..=301).contains(&right), "ends at the right: {right}");
        let (_, cut) = ink("A very long name for an app that cannot possibly fit", ELLIPSIS);
        assert!(cut <= 301, "is cut off with an ellipsis: {cut}");
        for symbol in "✕–⋯▾▸↗✓↓↑°".chars() {
            assert!(theme.letters.glyph(symbol, Font::Strong).coverage.iter().any(|&c| c > 0), "can draw {symbol}");
        }
    }
}
