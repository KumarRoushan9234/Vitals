//! Windows on Wayland desktops that let a small app stay on top: KDE, Sway, Hyprland, COSMIC and others.
//! Places are counted from the top left of the space panels leave free, which is how these desktops do it.
use crate::logic::Rect;
use crate::screen::{sleep_on, Input, Picture, Screen, Which};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};
use smithay_client_toolkit::reexports::client::protocol::{wl_callback, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use smithay_client_toolkit::reexports::client::{Connection, EventQueue, Proxy, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler, BTN_LEFT, BTN_RIGHT};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::{slot::SlotPool, Shm, ShmHandler};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use std::os::fd::{AsRawFd, RawFd};
use std::time::{Duration, Instant};

const ESCAPE: u32 = 1; // the key's number, the same on every keyboard layout
const PATIENCE: Duration = Duration::from_secs(5); // for the desktop's first answer

struct Pane {
    layer: LayerSurface,
    at: Rect,          // where it was last put
    settled: Rect,     // where the desktop had it when it sent the events now being read
    waiting: Option<Picture>, // drawn before the desktop had made the window
    ready: bool,
}

struct State {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    layers: LayerShell,
    shm: Shm,
    pool: SlotPool,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    // An empty window as large as is allowed: the only way to learn how much space panels leave.
    probe: Option<LayerSurface>,
    free: Option<(u32, u32)>,
    scale: i32,
    widget: Option<Pane>,
    popup: Option<Pane>,
    // Moving a window under a held button confuses pointer positions, and each desktop in its own way. So the
    // widget holds still, unseen, while this copy of it follows the pointer.
    dragged: Option<Pane>,
    holding: bool,
    // Unseen, over the whole screen and under the popup: a click on it closes the popup, as with any menu.
    // Desktops disagree too much about who has the keyboard to tell it any other way.
    catcher: Option<(LayerSurface, WpViewport)>,
    viewporter: WpViewporter,
    inputs: Vec<Input>,
}

pub struct Wayland { queue: EventQueue<State>, state: State }

impl Wayland {
    /// None when this desktop has no such windows, as on GNOME.
    pub fn open() -> Option<Wayland> {
        let conn = Connection::connect_to_env().ok()?;
        let (globals, queue) = registry_queue_init::<State>(&conn).ok()?;
        let qh = queue.handle();
        let shm = Shm::bind(&globals, &qh).ok()?;
        let state = State {
            registry: RegistryState::new(&globals), outputs: OutputState::new(&globals, &qh), seats: SeatState::new(&globals, &qh),
            compositor: CompositorState::bind(&globals, &qh).ok()?, layers: LayerShell::bind(&globals, &qh).ok()?,
            pool: SlotPool::new(4096, &shm).ok()?, shm, pointer: None, keyboard: None, probe: None, free: None, scale: 1,
            widget: None, popup: None, dragged: None, holding: false, catcher: None, viewporter: globals.bind(&qh, 1..=1, Quiet).ok()?, inputs: Vec::new(),
        };
        let mut screen = Wayland { queue, state };
        screen.queue.roundtrip(&mut screen.state).ok()?; // names every monitor and its scale
        screen.state.start_probe(&qh);
        let deadline = Instant::now() + PATIENCE;
        while screen.state.free.is_none() && Instant::now() < deadline { screen.turn(deadline, -1).ok()?; }
        screen.state.free?;
        screen.state.inputs.clear();
        Some(screen)
    }

    // Handles what has arrived, sleeping first when there is nothing yet.
    fn turn(&mut self, until: Instant, other: RawFd) -> Result<(), Box<dyn std::error::Error>> {
        if self.queue.dispatch_pending(&mut self.state)? > 0 && !self.state.inputs.is_empty() { return Ok(()); }
        self.queue.flush()?;
        if let Some(guard) = self.queue.prepare_read() {
            if sleep_on(guard.connection_fd().as_raw_fd(), other, until) { guard.read()?; }
        }
        self.queue.dispatch_pending(&mut self.state)?;
        Ok(())
    }
}

impl Screen for Wayland {
    fn area(&self, _near: Option<Rect>) -> Rect {
        let (w, h) = self.state.free.unwrap_or((1280, 720));
        Rect::new(0, 0, w as i32 * self.state.scale, h as i32 * self.state.scale)
    }

    fn scale(&self) -> f64 { self.state.scale as f64 }

    fn show(&mut self, which: Which, at: Rect, picture: Picture, grip: Option<Rect>) {
        let qh = self.queue.handle();
        self.state.show(&qh, which, at, picture, grip);
        let _ = self.queue.flush();
    }

    fn hide(&mut self, which: Which) {
        *self.state.pane(which) = None; // dropping it removes the window
        if which == Which::Popup { if let Some((_, viewport)) = self.state.catcher.take() { viewport.destroy(); } }
        if which == Which::Widget { (self.state.dragged, self.state.holding) = (None, false); }
        let _ = self.queue.flush();
    }

    fn wait(&mut self, until: Instant, other: RawFd) -> Vec<Input> {
        if self.turn(until, other).is_err() { return vec![Input::Closed]; }
        std::mem::take(&mut self.state.inputs)
    }
}

impl State {
    fn pane(&mut self, which: Which) -> &mut Option<Pane> {
        match which { Which::Widget => &mut self.widget, Which::Popup => &mut self.popup }
    }

    fn find(&self, surface: &wl_surface::WlSurface) -> Option<Which> {
        let is = |pane: &Option<Pane>| pane.as_ref().is_some_and(|p| p.layer.wl_surface() == surface);
        if is(&self.widget) { Some(Which::Widget) } else if is(&self.popup) { Some(Which::Popup) } else { None }
    }

    fn start_probe(&mut self, qh: &QueueHandle<State>) {
        let surface = self.compositor.create_surface(qh);
        let probe = self.layers.create_layer_surface(qh, surface, Layer::Background, Some("vitals-probe"), None);
        probe.set_anchor(Anchor::all());
        probe.commit();
        self.probe = Some(probe);
    }

    fn make(&self, qh: &QueueHandle<State>, at: Rect, keyboard: KeyboardInteractivity) -> Pane {
        let surface = self.compositor.create_surface(qh);
        let layer = self.layers.create_layer_surface(qh, surface, Layer::Overlay, Some("vitals-hwbar"), None);
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_keyboard_interactivity(keyboard);
        Pane { layer, at, settled: at, waiting: None, ready: false }
    }

    fn show(&mut self, qh: &QueueHandle<State>, which: Which, at: Rect, picture: Picture, grip: Option<Rect>) {
        let whole = Rect::new(0, 0, at.w, at.h);
        let dragging = which == Which::Widget && self.holding && self.widget.as_ref().is_some_and(|pane| pane.at != at || self.dragged.is_some());
        if dragging {
            let mut copy = self.dragged.take().unwrap_or_else(|| {
                let unseen = Picture { w: picture.w, h: picture.h, pixels: vec![0; picture.pixels.len()] };
                if let Some(pane) = &mut self.widget { attach(&mut self.pool, pane, self.scale, unseen); }
                self.make(qh, at, KeyboardInteractivity::None)
            });
            self.put(&mut copy, at, picture, Rect::default());
            self.dragged = Some(copy);
            if let Some(pane) = &mut self.widget { pane.at = at; }
            return;
        }
        if which == Which::Popup && self.catcher.is_none() { self.catch_clicks(qh); }
        let keyboard = if which == Which::Popup { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None };
        let mut pane = self.pane(which).take().unwrap_or_else(|| self.make(qh, at, keyboard));
        self.put(&mut pane, at, picture, grip.unwrap_or(whole));
        // Answered once the desktop has read all this: pointer positions from then on count from the new place.
        let moved = Moved { surface: pane.layer.wl_surface().clone(), at };
        if let Some(backend) = moved.surface.backend().upgrade() { Connection::from_backend(backend).display().sync(qh, moved); }
        *self.pane(which) = Some(pane);
        if which == Which::Widget { self.dragged = None; }
    }

    fn catch_clicks(&mut self, qh: &QueueHandle<State>) {
        let surface = self.compositor.create_surface(qh);
        let viewport = self.viewporter.get_viewport(&surface, qh, Quiet);
        let layer = self.layers.create_layer_surface(qh, surface, Layer::Overlay, Some("vitals-hwbar"), None);
        layer.set_anchor(Anchor::all());
        layer.set_exclusive_zone(-1); // over the panels too
        layer.commit();
        self.catcher = Some((layer, viewport));
    }

    fn put(&mut self, pane: &mut Pane, at: Rect, picture: Picture, takes_mouse: Rect) {
        let scale = self.scale;
        pane.at = at;
        pane.layer.set_size((at.w / scale) as u32, (at.h / scale) as u32);
        pane.layer.set_margin(at.y / scale, 0, 0, at.x / scale);
        if let Ok(region) = Region::new(&self.compositor) {
            region.add(takes_mouse.x / scale, takes_mouse.y / scale, takes_mouse.w / scale, takes_mouse.h / scale);
            pane.layer.wl_surface().set_input_region(Some(region.wl_region()));
        }
        if pane.ready { attach(&mut self.pool, pane, scale, picture); }
        else if pane.waiting.replace(picture).is_none() { pane.layer.commit(); } // asks for the window
    }

    fn check_scale(&mut self, scale: i32) {
        if scale == self.scale || scale < 1 { return; }
        self.scale = scale;
        self.inputs.push(Input::ScreenChanged);
    }
}

fn attach(pool: &mut SlotPool, pane: &Pane, scale: i32, picture: Picture) {
    let Ok((buffer, memory)) = pool.create_buffer(picture.w, picture.h, picture.w * 4, wl_shm::Format::Argb8888) else { return };
    memory[..picture.pixels.len()].copy_from_slice(&picture.pixels); // it may be handed out a little larger
    let surface = pane.layer.wl_surface();
    surface.set_buffer_scale(scale);
    surface.damage_buffer(0, 0, picture.w, picture.h);
    if buffer.attach_to(surface).is_ok() { pane.layer.commit(); }
}

// For things that never say anything back.
struct Quiet;

impl Dispatch2<WpViewporter, State> for Quiet {
    fn event(&self, _: &mut State, _: &WpViewporter, _: <WpViewporter as Proxy>::Event, _: &Connection, _: &QueueHandle<State>) {}
}

impl Dispatch2<WpViewport, State> for Quiet {
    fn event(&self, _: &mut State, _: &WpViewport, _: <WpViewport as Proxy>::Event, _: &Connection, _: &QueueHandle<State>) {}
}

struct Moved { surface: wl_surface::WlSurface, at: Rect }

impl Dispatch2<wl_callback::WlCallback, State> for Moved {
    fn event(&self, state: &mut State, _: &wl_callback::WlCallback, _: wl_callback::Event, _: &Connection, _: &QueueHandle<State>) {
        let Some(which) = state.find(&self.surface) else { return };
        if let Some(pane) = state.pane(which) { pane.settled = self.at; }
    }
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, qh: &QueueHandle<State>, layer: &LayerSurface) {
        // Its monitor is gone. Showing it again puts it on another one.
        if self.probe.as_ref() == Some(layer) { self.start_probe(qh); return; }
        if let Some(which) = self.find(layer.wl_surface()) { *self.pane(which) = None; }
        self.inputs.push(Input::ScreenChanged);
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<State>, layer: &LayerSurface, configure: LayerSurfaceConfigure, _: u32) {
        if self.probe.as_ref() == Some(layer) {
            if self.free != Some(configure.new_size) {
                self.free = Some(configure.new_size);
                self.inputs.push(Input::ScreenChanged);
            }
            return;
        }
        if let Some((_, viewport)) = self.catcher.as_ref().filter(|catcher| catcher.0 == *layer) {
            // One see-through pixel, stretched: a picture the size of the screen would cost megabytes.
            let (w, h) = configure.new_size;
            viewport.set_destination(w.max(1) as i32, h.max(1) as i32);
            let Ok((buffer, memory)) = self.pool.create_buffer(1, 1, 4, wl_shm::Format::Argb8888) else { return };
            memory.fill(0);
            if buffer.attach_to(layer.wl_surface()).is_ok() { layer.commit(); }
            return;
        }
        let panes = [&mut self.widget, &mut self.popup, &mut self.dragged];
        let Some(pane) = panes.into_iter().flatten().find(|pane| pane.layer == *layer) else { return };
        pane.ready = true;
        if let Some(picture) = pane.waiting.take() { attach(&mut self.pool, pane, self.scale, picture); }
    }
}

impl PointerHandler for State {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<State>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for event in events {
            let outside = self.catcher.as_ref().is_some_and(|catcher| *catcher.0.wl_surface() == event.surface);
            if outside && matches!(event.kind, PointerEventKind::Press { .. }) { self.inputs.push(Input::Dismiss); }
            let Some(which) = self.find(&event.surface) else { continue };
            let scale = self.scale as f64;
            let Some(pane) = self.pane(which) else { continue };
            // Counted from where the window is going, not from where it was when this was sent.
            let x = (event.position.0 * scale).floor() as i32 + pane.settled.x - pane.at.x;
            let y = (event.position.1 * scale).floor() as i32 + pane.settled.y - pane.at.y;
            if let PointerEventKind::Press { button: BTN_LEFT, .. } = event.kind { self.holding = which == Which::Widget; }
            if let PointerEventKind::Release { button: BTN_LEFT, .. } = event.kind { self.holding = false; }
            self.inputs.push(match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => Input::Move(which, x, y),
                PointerEventKind::Leave { .. } => Input::Leave(which),
                PointerEventKind::Press { button: BTN_LEFT, .. } => Input::Press(which, x, y),
                PointerEventKind::Release { button: BTN_LEFT, .. } => Input::Release(which, x, y),
                PointerEventKind::Release { button: BTN_RIGHT, .. } => Input::RightClick(which),
                _ => continue,
            });
        }
    }
}

// Read directly: Escape is the only key that matters, so there is no need for a keyboard layout library.
struct Keys;

impl Dispatch2<wl_keyboard::WlKeyboard, State> for Keys {
    fn event(&self, state: &mut State, _: &wl_keyboard::WlKeyboard, event: wl_keyboard::Event, _: &Connection, _: &QueueHandle<State>) {
        use smithay_client_toolkit::reexports::client::WEnum;
        if let wl_keyboard::Event::Key { key: ESCAPE, state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } = event {
            state.inputs.push(Input::Dismiss);
        }
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState { &mut self.seats }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<State>, _: wl_seat::WlSeat) {}
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<State>, _: wl_seat::WlSeat) {}

    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<State>, seat: wl_seat::WlSeat, capability: Capability) {
        match capability {
            Capability::Pointer if self.pointer.is_none() => self.pointer = self.seats.get_pointer(qh, &seat).ok(),
            Capability::Keyboard if self.keyboard.is_none() => self.keyboard = Some(seat.get_keyboard(qh, Keys)),
            _ => {}
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<State>, _: wl_seat::WlSeat, capability: Capability) {
        match capability {
            Capability::Pointer => if let Some(pointer) = self.pointer.take() { pointer.release(); },
            Capability::Keyboard => if let Some(keyboard) = self.keyboard.take() { keyboard.release(); },
            _ => {}
        }
    }
}

impl CompositorHandler for State {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<State>, surface: &wl_surface::WlSurface, scale: i32) {
        if self.find(surface) == Some(Which::Widget) { self.check_scale(scale); }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<State>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<State>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<State>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<State>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState { &mut self.outputs }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<State>, _: wl_output::WlOutput) {
        // Before the widget is anywhere, the sharpest monitor is the safest guess.
        if self.widget.is_none() {
            let scales = self.outputs.outputs().filter_map(|o| self.outputs.info(&o)).map(|info| info.scale_factor);
            self.scale = scales.max().unwrap_or(1).max(1);
        }
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<State>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<State>, _: wl_output::WlOutput) {}
}

impl ShmHandler for State { fn shm_state(&mut self) -> &mut Shm { &mut self.shm } }

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState { &mut self.registry }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(State);
delegate_dispatch2!(State);
