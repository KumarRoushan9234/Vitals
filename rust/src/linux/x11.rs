//! Windows on X11, and on GNOME through its X11 bridge: GNOME gives Wayland apps no way to stay on top.
use crate::logic::Rect;
use crate::screen::{sleep_on, Input, Picture, Screen, Which};
use std::os::fd::{AsRawFd, RawFd};
use std::time::Instant;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::ReplyOrIdError;
use x11rb::properties::WmSizeHints;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const ESCAPE: u8 = 9;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_WORKAREA, _NET_CURRENT_DESKTOP, _NET_ACTIVE_WINDOW, _NET_WM_NAME, UTF8_STRING, _MOTIF_WM_HINTS,
        _NET_WM_STATE, _NET_WM_STATE_ABOVE, _NET_WM_STATE_SKIP_TASKBAR, _NET_WM_STATE_SKIP_PAGER, _NET_WM_STATE_STICKY,
        _NET_WM_WINDOW_TYPE, _NET_WM_WINDOW_TYPE_UTILITY, _NET_WM_WINDOW_TYPE_NOTIFICATION,
    }
}

struct Pane { window: Window, at: Rect }

pub struct X11 {
    conn: RustConnection,
    root: Window,
    depth: u8,
    visual: Visualid,
    colormap: Colormap,
    gc: Gcontext,
    atoms: Atoms,
    shaped: bool,
    scale: f64,
    widget: Option<Pane>,
    popup: Option<Pane>,
    popup_had_focus: bool,
}

impl X11 {
    pub fn open() -> Result<X11, Box<dyn std::error::Error>> {
        let (conn, screen_index) = x11rb::connect(None)?;
        let screen = conn.setup().roots[screen_index].clone();
        let atoms = Atoms::new(&conn)?.reply()?;
        // See-through corners need a visual with an alpha channel. Without one they are black, which still works.
        let (depth, visual) = screen.allowed_depths.iter().filter(|d| d.depth == 32)
            .find_map(|d| d.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR).map(|v| (32, v.visual_id)))
            .unwrap_or((screen.root_depth, screen.root_visual));
        let colormap = conn.generate_id()?;
        conn.create_colormap(ColormapAlloc::NONE, colormap, screen.root, visual)?;
        let events = EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
        conn.change_window_attributes(screen.root, &ChangeWindowAttributesAux::new().event_mask(events))?;
        let shaped = conn.extension_information(shape::X11_EXTENSION_NAME)?.is_some();
        let dpi = x11rb::resource_manager::new_from_default(&conn)?.get_value::<f64>("Xft.dpi", "").ok().flatten().unwrap_or(96.0);
        // A graphics context only fits drawables of its own depth, so make it from one.
        let sample = conn.generate_id()?;
        conn.create_pixmap(depth, sample, screen.root, 1, 1)?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, sample, &CreateGCAux::new())?;
        conn.free_pixmap(sample)?;
        conn.flush()?;
        Ok(X11 { root: screen.root, depth, visual, colormap, gc, atoms, shaped, scale: (dpi / 96.0).clamp(1.0, 4.0),
                 widget: None, popup: None, popup_had_focus: false, conn })
    }

    fn numbers(&self, atom: Atom, kind: AtomEnum) -> Vec<u32> {
        self.conn.get_property(false, self.root, atom, kind, 0, 1024).ok().and_then(|c| c.reply().ok())
            .and_then(|r| Some(r.value32()?.collect())).unwrap_or_default()
    }

    fn create(&mut self, which: Which, at: Rect) -> Result<Window, ReplyOrIdError> {
        let window = self.conn.generate_id()?;
        let mask = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION
            | EventMask::LEAVE_WINDOW | EventMask::KEY_PRESS | EventMask::FOCUS_CHANGE;
        // The widget keeps out of the window manager's hands: nothing covers it and it never takes the focus.
        // The popup is a proper window, because it closes when it loses the focus.
        let aux = CreateWindowAux::new().background_pixel(0).border_pixel(0).colormap(self.colormap).event_mask(mask)
            .override_redirect((which == Which::Widget) as u32);
        self.conn.create_window(self.depth, window, self.root, at.x as i16, at.y as i16, at.w as u16, at.h as u16, 0,
                                WindowClass::INPUT_OUTPUT, self.visual, &aux)?;
        let a = &self.atoms;
        let set = |atom, kind: AtomEnum, values: &[u32]| self.conn.change_property32(PropMode::REPLACE, window, atom, kind, values).map(|_| ());
        let kind = if which == Which::Widget { a._NET_WM_WINDOW_TYPE_NOTIFICATION } else { a._NET_WM_WINDOW_TYPE_UTILITY };
        set(a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[kind])?;
        set(a._NET_WM_STATE, AtomEnum::ATOM, &[a._NET_WM_STATE_ABOVE, a._NET_WM_STATE_SKIP_TASKBAR, a._NET_WM_STATE_SKIP_PAGER, a._NET_WM_STATE_STICKY])?;
        self.conn.change_property32(PropMode::REPLACE, window, a._MOTIF_WM_HINTS, a._MOTIF_WM_HINTS, &[2, 0, 0, 0, 0])?; // no title bar
        self.conn.change_property8(PropMode::REPLACE, window, a._NET_WM_NAME, a.UTF8_STRING, b"Vitals")?;
        self.conn.change_property8(PropMode::REPLACE, window, AtomEnum::WM_CLASS, AtomEnum::STRING, b"vitals-hwbar\0vitals-hwbar\0")?;
        self.hint(window, at)?;
        Ok(window)
    }

    // Tells the window manager the place and size are ours to choose.
    fn hint(&self, window: Window, at: Rect) -> Result<(), ReplyOrIdError> {
        let hints = WmSizeHints {
            position: Some((x11rb::properties::WmSizeHintsSpecification::UserSpecified, at.x, at.y)),
            size: Some((x11rb::properties::WmSizeHintsSpecification::UserSpecified, at.w, at.h)),
            min_size: Some((at.w, at.h)), max_size: Some((at.w, at.h)), ..WmSizeHints::new()
        };
        hints.set_normal_hints(&self.conn, window)?;
        Ok(())
    }

    fn try_show(&mut self, which: Which, at: Rect, picture: Picture, grip: Option<Rect>) -> Result<(), Box<dyn std::error::Error>> {
        let before = match which { Which::Widget => &self.widget, Which::Popup => &self.popup }.as_ref().map(|p| (p.window, p.at));
        let window = match before { Some((window, _)) => window, None => self.create(which, at)? };
        if before.is_some_and(|(_, old)| old != at) {
            self.hint(window, at)?;
            let place = ConfigureWindowAux::new().x(at.x).y(at.y).width(at.w as u32).height(at.h as u32);
            self.conn.configure_window(window, &place)?;
        }
        if self.shaped {
            let area = grip.map_or(Rectangle { x: 0, y: 0, width: at.w as u16, height: at.h as u16 },
                                   |g| Rectangle { x: g.x as i16, y: g.y as i16, width: g.w as u16, height: g.h as u16 });
            self.conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, window, 0, 0, &[area])?;
        }
        // Kept as the background, so the server repaints it by itself.
        let pixmap = self.conn.generate_id()?;
        self.conn.create_pixmap(self.depth, pixmap, window, picture.w as u16, picture.h as u16)?;
        let row = picture.w as usize * 4;
        let rows = (self.conn.maximum_request_bytes().saturating_sub(64) / row).max(1);
        for (i, part) in picture.pixels.chunks(rows * row).enumerate() {
            let height = (part.len() / row) as u16;
            self.conn.put_image(ImageFormat::Z_PIXMAP, pixmap, self.gc, picture.w as u16, height, 0, (i * rows) as i16, 0, self.depth, part)?;
        }
        self.conn.change_window_attributes(window, &ChangeWindowAttributesAux::new().background_pixmap(pixmap))?;
        self.conn.clear_area(false, window, 0, 0, 0, 0)?;
        self.conn.free_pixmap(pixmap)?;
        if before.is_none() {
            self.conn.map_window(window)?;
            if which == Which::Popup {
                self.popup_had_focus = false;
                // As a click on a taskbar would: this asks for the focus on the user's behalf.
                let ask = ClientMessageEvent::new(32, window, self.atoms._NET_ACTIVE_WINDOW, [2, x11rb::CURRENT_TIME, 0, 0, 0]);
                self.conn.send_event(false, self.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ask)?;
            }
        }
        *match which { Which::Widget => &mut self.widget, Which::Popup => &mut self.popup } = Some(Pane { window, at });
        self.conn.flush()?;
        Ok(())
    }

    fn translate(&mut self, event: Event, inputs: &mut Vec<Input>) {
        let popup = self.popup.as_ref().map(|p| p.window);
        let find = |window: Window| {
            [(Which::Widget, &self.widget), (Which::Popup, &self.popup)].into_iter()
                .find_map(|(which, pane)| pane.as_ref().filter(|p| p.window == window).map(|p| (which, p.at)))
        };
        // From the screen's corner minus where the window was last put: the window may move before this is read.
        let local = |at: Rect, x: i16, y: i16| (x as i32 - at.x, y as i32 - at.y);
        match event {
            Event::ButtonPress(e) if e.detail == 1 => if let Some((which, at)) = find(e.event) {
                let (x, y) = local(at, e.root_x, e.root_y);
                inputs.push(Input::Press(which, x, y));
            },
            Event::ButtonRelease(e) => if let Some((which, at)) = find(e.event) {
                let (x, y) = local(at, e.root_x, e.root_y);
                match e.detail { 1 => inputs.push(Input::Release(which, x, y)), 3 => inputs.push(Input::RightClick(which)), _ => {} }
            },
            Event::MotionNotify(e) => if let Some((which, at)) = find(e.event) {
                let (x, y) = local(at, e.root_x, e.root_y);
                inputs.push(Input::Move(which, x, y));
            },
            Event::LeaveNotify(e) if e.mode == NotifyMode::NORMAL => if let Some((which, _)) = find(e.event) { inputs.push(Input::Leave(which)); },
            Event::KeyPress(e) if e.detail == ESCAPE => inputs.push(Input::Dismiss),
            Event::FocusIn(e) if Some(e.event) == popup => self.popup_had_focus = true,
            Event::FocusOut(e) if Some(e.event) == popup && self.popup_had_focus && e.mode != NotifyMode::GRAB => inputs.push(Input::PopupLostFocus),
            // The window manager may have its own idea of where the popup goes.
            Event::ConfigureNotify(e) if Some(e.window) == popup => {
                let place = self.conn.translate_coordinates(e.window, self.root, 0, 0).ok().and_then(|c| c.reply().ok());
                if let (Some(place), Some(pane)) = (place, &mut self.popup) { (pane.at.x, pane.at.y) = (place.dst_x as i32, place.dst_y as i32); }
            }
            Event::ConfigureNotify(e) if e.window == self.root => inputs.push(Input::ScreenChanged),
            Event::PropertyNotify(e) if e.atom == self.atoms._NET_WORKAREA => inputs.push(Input::ScreenChanged),
            _ => {}
        }
    }

    // Every screen, the main one first.
    fn screens(&self) -> Vec<Rect> {
        let reply = self.conn.randr_get_monitors(self.root, true).ok().and_then(|c| c.reply().ok());
        let mut monitors: Vec<randr::MonitorInfo> = reply.map(|r| r.monitors).unwrap_or_default();
        monitors.sort_by_key(|m| !m.primary);
        monitors.iter().map(|m| Rect::new(m.x as i32, m.y as i32, m.width as i32, m.height as i32)).collect()
    }
}

impl Screen for X11 {
    fn area(&self, near: Option<Rect>) -> Rect {
        let screens = self.screens();
        let overlap = |s: &Rect, r: Rect| {
            let (w, h) = (s.right().min(r.right()) - s.x.max(r.x), s.bottom().min(r.bottom()) - s.y.max(r.y));
            w.max(0) as i64 * h.max(0) as i64
        };
        let nearest = near.and_then(|r| screens.iter().max_by_key(|s| overlap(s, r)).filter(|s| overlap(s, r) > 0).copied());
        let whole = self.conn.get_geometry(self.root).ok().and_then(|c| c.reply().ok())
            .map_or(Rect::new(0, 0, 1280, 720), |g| Rect::new(0, 0, g.width as i32, g.height as i32));
        let screen = nearest.or(screens.first().copied()).unwrap_or(whole);
        // One rectangle for all screens together, so it only says something about the edges they share with it.
        let desktop = self.numbers(self.atoms._NET_CURRENT_DESKTOP, AtomEnum::CARDINAL).first().copied().unwrap_or(0) as usize;
        let free = self.numbers(self.atoms._NET_WORKAREA, AtomEnum::CARDINAL);
        let (desktops, _) = free.as_chunks::<4>();
        let Some(&[x, y, w, h]) = desktops.get(desktop).or(desktops.first()) else { return screen };
        let free = Rect::new(x as i32, y as i32, w as i32, h as i32);
        let (left, top) = (screen.x.max(free.x), screen.y.max(free.y));
        let (right, bottom) = (screen.right().min(free.right()), screen.bottom().min(free.bottom()));
        if right <= left || bottom <= top { screen } else { Rect::new(left, top, right - left, bottom - top) }
    }

    fn scale(&self) -> f64 { self.scale }

    fn show(&mut self, which: Which, at: Rect, picture: Picture, grip: Option<Rect>) {
        if let Err(error) = self.try_show(which, at, picture, grip) { eprintln!("vitals: {error}"); }
    }

    fn hide(&mut self, which: Which) {
        let pane = match which { Which::Widget => self.widget.take(), Which::Popup => self.popup.take() };
        if let Some(pane) = pane { let _ = self.conn.destroy_window(pane.window); }
        let _ = self.conn.flush();
    }

    fn raise(&mut self) {
        let Some(pane) = &self.widget else { return };
        let _ = self.conn.configure_window(pane.window, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        let _ = self.conn.flush();
    }

    fn wait(&mut self, until: Instant, other: RawFd) -> Vec<Input> {
        let mut inputs = Vec::new();
        let mut slept = false;
        loop {
            match self.conn.poll_for_event() {
                Ok(Some(event)) => { self.translate(event, &mut inputs); continue; }
                Err(_) => { inputs.push(Input::Closed); return inputs; }
                Ok(None) => {}
            }
            if slept || !inputs.is_empty() { return inputs; }
            sleep_on(self.conn.stream().as_raw_fd(), other, until);
            slept = true;
        }
    }
}
