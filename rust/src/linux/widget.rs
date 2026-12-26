//! The app: one loop that reads, draws and answers the mouse. How windows get on screen is up to `Screen`.
use crate::face::Face;
use crate::gpu;
use crate::logic::{self, Point, Rect, Settings};
use crate::popup::{Facts, Hit, Item, Popup, WIDTH};
use crate::reading::{Alarm, Metric, Metrics, Reading};
use crate::screen::{Input, Picture, Screen, Which};
use crate::sensors::{self, Processes, Sensors};
use crate::ui::{self, Canvas, Theme};
use crate::update;
use crate::upgrade;
use crate::wayland::Wayland;
use crate::x11::X11;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const NAME: &str = "vitals-hwbar";
const READ: Duration = Duration::from_secs(2);
const FIRST_READ: Duration = Duration::from_millis(500); // usage is a rate, so the first figures need a second look
const SAMPLE: Duration = Duration::from_secs(2);
const FIRST_SAMPLE: Duration = Duration::from_millis(600);
const SAME_CLICK: Duration = Duration::from_millis(500); // a click this soon after the popup lost focus is what closed it
const DRAG_FROM: i32 = 4;
const TASK_MANAGERS: [&str; 6] =
    ["gnome-system-monitor", "plasma-systemmonitor", "missioncenter", "resources", "xfce4-taskmanager", "ksysguard"];

struct Open { popup: Popup, at: Rect, processes: Processes, next_sample: Instant }

struct Drag { grabbed: (i32, i32), from: Point, moved: bool }

struct App {
    screen: Box<dyn Screen>,
    face: Face,
    at: Rect, // where the widget is
    popup: Option<Open>,
    sensors: Sensors,
    settings_path: PathBuf,
    drag: Option<Drag>,
    popup_was_open: bool,
    dismissed: Option<Instant>,
    hidden: bool,
    told_hidden: bool,
    alarm: Alarm,
    next_read: Option<Instant>,
    next_frame: Option<Instant>,
    repaint: (bool, bool), // the widget, the popup
    quit: bool,
    update: update::State, // what the popup last showed
    restart: bool,
}

impl App {
    fn new(screen: Box<dyn Screen>, settings_path: PathBuf) -> App {
        let settings = Settings::parse(&std::fs::read_to_string(&settings_path).unwrap_or_default());
        let mut face = Face::new(Theme::new(screen.scale()), settings);
        face.moving = true;
        let mut app = App {
            screen, face, at: Rect::default(), popup: None, sensors: Sensors::new(), settings_path, drag: None,
            popup_was_open: false, dismissed: None, hidden: false, told_hidden: false, alarm: Alarm::default(),
            next_read: None, next_frame: None, repaint: (true, false), quit: false, update: update::State::Idle, restart: false,
        };
        app.read();
        app.next_read = Some(Instant::now() + FIRST_READ);
        app.place();
        app
    }

    fn save(&self) {
        let folder = self.settings_path.parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(error) = folder.and_then(|()| logic::save(&self.settings_path, &self.face.settings.serialize())) {
            say(&format!("Vitals could not save settings: {error}"));
        }
    }

    // A warning needs the temperature even when it is not on show.
    fn wanted(&self) -> Metrics {
        let watched = if self.face.settings.alert { Metrics::of(&[Metric::Gpu]) } else { Metrics::NONE };
        self.face.settings.show.and(watched)
    }

    fn read(&mut self) {
        let reading = self.sensors.read(self.wanted(), self.face.settings.gpu.as_deref());
        self.apply(reading);
        if !self.face.settings.alert { return; }
        if let Some(warning) = self.alarm.check(&reading) { say(&warning); }
    }

    fn apply(&mut self, reading: Reading) {
        let (changed, frames) = self.face.show(reading);
        self.animate(frames);
        self.repaint.0 |= changed;
        self.repaint.1 = true; // its graphs move along with every reading
    }

    fn animate(&mut self, frames: Option<u32>) {
        self.next_frame = frames.map(|ms| Instant::now() + Duration::from_millis(ms as u64));
    }

    fn area(&self) -> Rect { self.screen.area(Some(self.at)) }

    /// Puts the widget where it belongs: where the user left it, or in the corner.
    fn place(&mut self) {
        let (w, h) = self.face.size();
        let settings = &self.face.settings;
        let chosen = settings.pinned.or(settings.free).map(|p| Rect::new(p.x, p.y, w, h));
        let point = logic::choose(settings, self.screen.area(chosen), Rect::default(), false, w, h, self.face.theme.px(10));
        self.at = Rect::new(point.x, point.y, w, h);
        self.repaint.0 = true;
    }

    /// Changes a setting that alters the widget's size, growing or shrinking towards the nearest screen corner.
    fn reshape(&mut self, change: impl FnOnce(&mut Settings)) {
        let (old, area) = (self.at, self.area());
        change(&mut self.face.settings);
        let (w, h) = self.face.size();
        let settings = &mut self.face.settings;
        for point in [&mut settings.free, &mut settings.pinned].into_iter().flatten() {
            *point = logic::resize(Rect::new(point.x, point.y, old.w, old.h), w, h, area);
        }
        self.save();
        self.place();
    }

    fn conceal(&mut self) {
        self.close_popup();
        (self.hidden, self.face.hovered, self.face.moving, self.drag, self.next_frame) = (true, false, false, None, None);
        self.face.stop();
        self.screen.hide(Which::Widget);
        if !self.face.settings.alert { self.next_read = None; } // nobody is looking
        if !std::mem::replace(&mut self.told_hidden, true) { say("Still running. Open Vitals again to bring it back."); }
    }

    fn reveal(&mut self) {
        if !self.hidden { return; }
        (self.hidden, self.face.moving) = (false, true);
        if !self.face.settings.alert { self.face.history.forget_graph(); } // nothing was read meanwhile
        self.face.theme.reload();
        self.read();
        self.next_read = Some(Instant::now() + READ);
        self.place();
    }

    fn open_popup(&mut self) {
        self.face.theme.reload();
        let facts = Facts {
            info: sensors::system_info(), available: sensors::available(), gpus: gpu::names(),
            shortcut: false, // desktops keep those to themselves; theirs can run `vitals-hwbar --toggle`
            task_manager: task_manager().is_some(),
            self_update: upgrade::can_install(),
        };
        let mut popup = Popup::new(facts, starts_at_login());
        let (area, scale) = (self.area(), self.face.theme.scale);
        let h = self.face.theme.px(popup.arrange(&self.face, (area.h as f64 / scale) as i32));
        let (w, gap) = (self.face.theme.px(WIDTH), self.face.theme.px(8));
        let x = (self.at.right() - w).min(area.right() - w).max(area.x);
        let mut y = self.at.y - h - gap;
        popup.above = y >= area.y;
        if !popup.above { y = (self.at.bottom() + gap).min(area.bottom() - h).max(area.y); }
        let mut processes = Processes::new();
        popup.samples = processes.sample();
        self.popup = Some(Open { popup, at: Rect::new(x, y, w, h), processes, next_sample: Instant::now() + FIRST_SAMPLE });
        self.repaint = (true, true);
    }

    fn close_popup(&mut self) {
        if self.popup.take().is_some() { self.screen.hide(Which::Popup); }
    }

    // Gives the popup the size its contents now need, growing away from the widget.
    fn resize_popup(&mut self) {
        let area = self.area();
        let Some(open) = &mut self.popup else { return };
        let theme = &self.face.theme;
        let h = theme.px(open.popup.arrange(&self.face, (area.h as f64 / theme.scale) as i32));
        open.at = Rect { y: logic::unfold_top(open.popup.above, open.at, h, area), h, ..open.at };
        self.repaint.1 = true;
    }

    fn handle(&mut self, input: Input) {
        match input {
            Input::Press(Which::Widget, x, y) => self.press(x, y),
            Input::Move(Which::Widget, x, y) => self.drag_to(x, y),
            Input::Release(Which::Widget, x, y) => self.release(x, y),
            Input::Leave(Which::Widget) => { self.face.hovered = false; self.repaint.0 = true; }
            Input::RightClick(Which::Widget) => self.toggle_popup(),
            Input::Move(Which::Popup, _, y) => self.point_at(Some(y)),
            Input::Leave(Which::Popup) => self.point_at(None),
            Input::Release(Which::Popup, x, y) => self.click(x, y),
            Input::Press(Which::Popup, ..) | Input::RightClick(Which::Popup) => {}
            Input::Dismiss => self.close_popup(),
            Input::PopupLostFocus => { self.dismissed = Some(Instant::now()); self.close_popup(); }
            Input::ScreenChanged => self.fit_screen(),
            Input::Closed => self.quit = true,
        }
    }

    fn fit_screen(&mut self) {
        if self.screen.scale() != self.face.theme.scale {
            self.close_popup();
            self.face.theme = Theme::new(self.screen.scale());
        }
        if self.drag.is_none() { self.place(); }
    }

    fn toggle_popup(&mut self) { if self.popup.is_some() { self.close_popup(); } else { self.open_popup(); } }

    fn press(&mut self, x: i32, y: i32) {
        // Clicking the widget may have taken the focus from the popup a moment ago.
        self.popup_was_open = self.popup.is_some() || self.dismissed.take().is_some_and(|at| at.elapsed() < SAME_CLICK);
        let face = &self.face;
        let button = [face.close_area(), face.minimise_area(), face.grip_area()].iter().any(|area| area.contains(x, y));
        if face.settings.pinned.is_none() && !button { self.drag = Some(Drag { grabbed: (x, y), from: self.at.point(), moved: false }); }
    }

    fn drag_to(&mut self, x: i32, y: i32) {
        self.repaint.0 |= !std::mem::replace(&mut self.face.hovered, true);
        let Some(drag) = &mut self.drag else { return };
        let to = Point { x: self.at.x + x - drag.grabbed.0, y: self.at.y + y - drag.grabbed.1 };
        drag.moved |= (to.x - drag.from.x).abs() + (to.y - drag.from.y).abs() >= self.face.theme.px(DRAG_FROM);
        if !drag.moved || to == self.at.point() { return; }
        (self.at.x, self.at.y) = (to.x, to.y);
        self.repaint.0 = true;
    }

    fn release(&mut self, x: i32, y: i32) {
        if self.drag.take().is_some_and(|drag| drag.moved) {
            self.face.settings.free = Some(self.at.point());
            self.save();
            return self.place();
        }
        if !Rect::new(0, 0, self.at.w, self.at.h).contains(x, y) { return; } // let go somewhere else: they changed their mind
        let face = &self.face;
        if face.close_area().contains(x, y) { self.conceal(); }
        else if face.minimise_area().contains(x, y) { self.reshape(|s| s.mini = true); }
        else if face.settings.mini && !face.grip_area().contains(x, y) { self.reshape(|s| s.mini = false); }
        else if self.popup.is_some() { self.close_popup(); }
        else if !self.popup_was_open { self.open_popup(); }
    }

    fn point_at(&mut self, y: Option<i32>) {
        if let Some(open) = &mut self.popup { self.repaint.1 |= open.popup.point_at(&self.face.theme, y); }
    }

    fn click(&mut self, x: i32, y: i32) {
        let Some(open) = self.popup.as_mut().filter(|open| Rect::new(0, 0, open.at.w, open.at.h).contains(x, y)) else { return };
        self.repaint.1 = true;
        match open.popup.hit(&self.face.theme, x, y) {
            Hit::Item(item) => self.choose(item),
            Hit::Opacity(percent) => { self.face.settings.opacity = percent; self.save(); self.repaint.0 = true; }
            Hit::Show(metric) => {
                self.reshape(|s| s.show = s.show.toggled(metric));
                let (_, frames) = self.face.refresh();
                self.animate(frames);
                self.read();
                self.resize_popup();
            }
            Hit::End(name) => {
                if !sensors::end(&name, &open.popup.samples) { say("That app could not be ended completely."); }
                open.next_sample = Instant::now() + Duration::from_millis(100); // show the list without it
            }
            Hit::Redraw | Hit::Nothing => {}
        }
    }

    fn choose(&mut self, item: Item) {
        let settings = &mut self.face.settings;
        match item {
            Item::Pc | Item::Settings => {
                if let Some(open) = &mut self.popup { open.popup.unfold(item); }
                self.resize_popup();
            }
            Item::Mini => self.reshape(|s| s.mini = !s.mini),
            Item::Vertical => self.reshape(|s| s.vertical = !s.vertical),
            Item::ClickThrough => self.reshape(|s| s.click_through = !s.click_through),
            Item::Lock => {
                settings.pinned = if settings.pinned.is_some() { None } else { Some(self.at.point()) };
                self.save();
                self.place();
            }
            Item::Alert => { settings.alert = !settings.alert; self.alarm = Alarm::default(); self.save(); }
            Item::Graphics => {
                settings.gpu = self.popup.as_ref().and_then(|open| open.popup.next_gpu(settings.gpu.as_deref()));
                self.face.history = Default::default(); // another card's graph and peak would mislead
                self.save();
                self.read();
            }
            Item::Startup => {
                let on = !starts_at_login();
                settings.startup = on;
                self.save();
                if let Err(error) = set_starts_at_login(on) { say(&format!("Vitals could not change that: {error}")); }
                if let Some(open) = &mut self.popup { open.popup.startup = starts_at_login(); }
            }
            Item::Reset => { (settings.free, settings.pinned) = (None, None); self.save(); self.place(); }
            Item::TaskManager => {
                if let Some(program) = task_manager() { run_aside(Command::new(program)); }
                self.close_popup();
            }
            Item::Update => if update::clicked(|| {}) {
                let mut command = Command::new("xdg-open");
                command.arg(update::PAGE);
                run_aside(command);
                self.close_popup();
            },
            Item::Quit => self.quit = true,
            Item::Show | Item::Opacity | Item::Shortcut => {}
        }
    }

    /// Does whatever is due and returns when to look again.
    fn tick(&mut self) -> Instant {
        let now = Instant::now();
        let due = |time: Option<Instant>| time.is_some_and(|t| t <= now);
        if due(self.next_read) {
            self.next_read = Some(now + READ);
            self.read();
            if !self.hidden { self.screen.raise(); }
        }
        if due(self.next_frame) {
            self.repaint.0 = true;
            let frames = self.face.next_frame();
            self.animate(frames);
        }
        if let Some(open) = self.popup.as_mut().filter(|open| open.next_sample <= now) {
            if open.popup.asking.is_none() { open.popup.samples = open.processes.sample(); } // the list holds still for an answer
            open.next_sample = now + SAMPLE;
            self.repaint.1 = true;
        }
        let state = update::state();
        if state != self.update {
            self.repaint.1 = true;
            if state == update::State::Ready { (self.quit, self.restart) = (true, true); }
            self.update = state;
        }
        self.draw();
        // The answer comes from another thread, so look for it often while one is on its way.
        let answer = matches!(self.update, update::State::Checking | update::State::Installing).then(|| now + Duration::from_millis(200));
        let times = [self.next_read, self.next_frame, self.popup.as_ref().map(|open| open.next_sample), answer];
        times.into_iter().flatten().min().unwrap_or(now + Duration::from_secs(60))
    }

    fn draw(&mut self) {
        let (widget, popup) = std::mem::take(&mut self.repaint);
        if widget && !self.hidden {
            let settings = &self.face.settings;
            let picture = picture(self.face.theme.canvas(self.at.w, self.at.h), settings.opacity, |canvas| self.face.draw(canvas));
            let grip = settings.click_through.then(|| self.face.grip_area());
            self.screen.show(Which::Widget, self.at, picture, grip);
        }
        if let Some(open) = self.popup.as_mut().filter(|_| popup) {
            let picture = picture(self.face.theme.canvas(open.at.w, open.at.h), 100, |canvas| open.popup.draw(&self.face, canvas));
            self.screen.show(Which::Popup, open.at, picture, None);
        }
    }

    fn obey(&mut self, request: &str) {
        match request {
            "quit" => self.quit = true,
            "toggle" if !self.hidden => { self.told_hidden = true; self.conceal(); } // they know how to get it back
            _ => self.reveal(),
        }
    }
}

fn picture(canvas: Canvas, opacity: i32, draw: impl FnOnce(&Canvas)) -> Picture {
    draw(&canvas);
    Picture { w: canvas.w, h: canvas.h, pixels: canvas.finish(opacity) }
}

// Starts a program and forgets it. Someone has to wait for it, or it stays behind as a zombie.
fn run_aside(mut command: Command) {
    std::thread::spawn(move || { let _ = command.status(); });
}

fn say(text: &str) {
    if cfg!(test) { return; }
    let mut command = Command::new("notify-send");
    command.args(["--app-name=Vitals", "--icon=vitals-hwbar", "--", "Vitals", text]);
    run_aside(command);
}

fn task_manager() -> Option<PathBuf> {
    let folders: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
    TASK_MANAGERS.iter().find_map(|name| folders.iter().map(|f| f.join(name)).find(|program| program.is_file()))
}

fn autostart_file() -> PathBuf { ui::config_folder().join("autostart").join(format!("{NAME}.desktop")) }

fn starts_at_login() -> bool { autostart_file().exists() }

fn set_starts_at_login(on: bool) -> std::io::Result<()> {
    let file = autostart_file();
    if !on { return if file.exists() { std::fs::remove_file(file) } else { Ok(()) }; }
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new("/")))?;
    logic::save(&file, &desktop_entry(&std::env::current_exe()?.to_string_lossy()))
}

// Quoted the way desktop files want it. TryExec: nothing happens at login once the app is gone.
fn desktop_entry(program: &str) -> String {
    let once = program.replace('\\', "\\\\");
    let mut quoted = String::new();
    for letter in program.chars() {
        match letter {
            '"' | '`' | '$' => { quoted += "\\\\"; quoted.push(letter); }
            '\\' => quoted += "\\\\\\\\",
            '%' => quoted += "%%",
            _ => quoted.push(letter),
        }
    }
    format!("[Desktop Entry]\nType=Application\nName=Vitals HWBar\nTryExec={once}\nExec=\"{quoted}\"\nIcon={NAME}\nTerminal=false\n")
}

fn socket_path() -> PathBuf {
    let private = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|folder| folder.is_dir());
    private.unwrap_or_else(|| ui::config_folder().join(NAME)).join(format!("{NAME}.sock"))
}

pub fn run() {
    let request = match std::env::args().nth(1).as_deref() {
        None => "show",
        Some("--toggle") => "toggle",
        Some("--quit") => "quit",
        Some("--version") => return println!("{}", env!("CARGO_PKG_VERSION")),
        Some(_) => return println!("Usage: {NAME} [--toggle | --quit | --version]"),
    };
    upgrade::program(); // noted while the file is still the one running
    // One Vitals per user: a second start passes its wish on to the first.
    let path = socket_path();
    if let Ok(mut running) = UnixStream::connect(&path) {
        let _ = running.write_all(request.as_bytes());
        let _ = running.shutdown(std::net::Shutdown::Write);
        let _ = running.read(&mut [0]); // closed once it has been dealt with
        return;
    }
    if request == "quit" { return; }
    let settings_path = ui::config_folder().join(NAME).join("settings.txt");
    if let Some(folder) = path.parent() { let _ = std::fs::create_dir_all(folder); }
    let _ = std::fs::remove_file(&path); // left behind by a crash
    let listener = UnixListener::bind(&path).and_then(|l| l.set_nonblocking(true).map(|()| l));
    let Ok(listener) = listener.inspect_err(|error| eprintln!("vitals: {}: {error}", path.display())) else { std::process::exit(1) };

    let screen: Box<dyn Screen> = if let Some(wayland) = Wayland::open() { Box::new(wayland) } else {
        match X11::open() {
            Ok(x11) => Box::new(x11),
            Err(error) => {
                eprintln!("vitals: there is no desktop to show it on: {error}");
                let _ = std::fs::remove_file(&path);
                std::process::exit(1);
            }
        }
    };
    let first_time = !settings_path.exists();
    let mut app = App::new(screen, settings_path);
    if first_time {
        app.save();
        if let Err(error) = set_starts_at_login(true) { eprintln!("vitals: {error}"); }
    }
    while !app.quit {
        let until = app.tick();
        for input in app.screen.wait(until, listener.as_raw_fd()) { app.handle(input); }
        while let Ok((mut client, _)) = listener.accept() {
            let mut request = [0u8; 16];
            let _ = client.set_read_timeout(Some(Duration::from_millis(200)));
            let length = client.read(&mut request).unwrap_or(0);
            app.obey(&String::from_utf8_lossy(&request[..length]));
        }
    }
    let _ = std::fs::remove_file(&path);
    if app.restart {
        drop((app, listener));
        let error = Command::new(upgrade::program()).exec(); // only returns when it could not
        eprintln!("vitals: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::os::fd::RawFd;
    use std::rc::Rc;

    #[derive(Default)]
    struct Seen { widget: Option<(Rect, Option<Rect>)>, popup: Option<Rect> }

    struct Pretend(Rc<RefCell<Seen>>);

    impl Screen for Pretend {
        fn area(&self, _: Option<Rect>) -> Rect { Rect::new(0, 30, 1920, 1050) }
        fn scale(&self) -> f64 { 1.0 }
        fn show(&mut self, which: Which, at: Rect, picture: Picture, grip: Option<Rect>) {
            assert_eq!((picture.w, picture.h, picture.pixels.len()), (at.w, at.h, (at.w * at.h * 4) as usize));
            let mut seen = self.0.borrow_mut();
            match which { Which::Widget => seen.widget = Some((at, grip)), Which::Popup => seen.popup = Some(at) }
        }
        fn hide(&mut self, which: Which) {
            let mut seen = self.0.borrow_mut();
            match which { Which::Widget => seen.widget = None, Which::Popup => seen.popup = None }
        }
        fn wait(&mut self, _: Instant, _: RawFd) -> Vec<Input> { Vec::new() }
    }

    fn start(name: &str) -> (App, Rc<RefCell<Seen>>, PathBuf) {
        let folder = std::env::temp_dir().join(format!("vitals-app-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let seen = Rc::new(RefCell::new(Seen::default()));
        let mut app = App::new(Box::new(Pretend(seen.clone())), folder.join("settings.txt"));
        app.tick();
        (app, seen, folder)
    }

    fn click(app: &mut App, which: Which, x: i32, y: i32) {
        for input in [Input::Press(which, x, y), Input::Release(which, x, y)] { app.handle(input); }
        app.tick();
    }

    fn pick(app: &mut App, item: Item) {
        let y = app.popup.as_ref().unwrap().popup.menu.iter().find(|row| row.0 == item).unwrap().1;
        click(app, Which::Popup, 40, y + 5);
    }

    #[test]
    fn the_mouse_works_as_on_windows() {
        let (mut app, seen, folder) = start("mouse");
        let widget = || seen.borrow().widget.map(|w| w.0);
        let popup = || seen.borrow().popup;
        let corner = widget().unwrap();
        assert_eq!((corner.right(), corner.bottom()), (1910, 1070), "in the corner with a gap");

        click(&mut app, Which::Widget, 20, 10);
        assert!(popup().unwrap().bottom() < corner.y, "the popup opens above it");
        click(&mut app, Which::Widget, 20, 10);
        assert_eq!(popup(), None);
        click(&mut app, Which::Widget, 20, 10);
        app.handle(Input::PopupLostFocus);
        click(&mut app, Which::Widget, 20, 10);
        assert_eq!(popup(), None, "the click that closed it does not open it again");
        click(&mut app, Which::Widget, 20, 10);
        app.handle(Input::Dismiss);
        assert_eq!(popup(), None);

        app.handle(Input::Press(Which::Widget, 20, 10));
        app.handle(Input::Move(Which::Widget, 21, 11));
        app.tick();
        assert_eq!(widget().unwrap(), corner, "a trembling hand is not a drag");
        app.handle(Input::Move(Which::Widget, 20 - 500, 10 - 400));
        app.handle(Input::Release(Which::Widget, 20, 10));
        app.tick();
        assert_eq!(widget().unwrap().point(), Point { x: corner.x - 500, y: corner.y - 400 });
        assert_eq!(popup(), None, "a drag is not a click");
        let saved = Settings::parse(&std::fs::read_to_string(folder.join("settings.txt")).unwrap());
        assert_eq!(saved.free, Some(Point { x: corner.x - 500, y: corner.y - 400 }));

        let minimise = app.face.minimise_area();
        click(&mut app, Which::Widget, minimise.x + 5, minimise.y + 5);
        assert!(widget().unwrap().w < 100);
        click(&mut app, Which::Widget, 10, 10);
        assert_eq!(widget().unwrap().w, corner.w);

        let close = app.face.close_area();
        click(&mut app, Which::Widget, close.x + 5, close.y + 5);
        assert!(widget().is_none() && !app.quit, "the cross only hides it");
        assert!(app.next_read.is_none(), "and nothing is read meanwhile");
        app.obey("show");
        app.tick();
        assert!(widget().is_some());
        app.obey("toggle");
        assert!(widget().is_none());
        app.obey("toggle");
        app.obey("quit");
        assert!(app.quit);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn settings_do_what_they_say() {
        let (mut app, seen, folder) = start("settings");
        let widget = || seen.borrow().widget.unwrap();
        click(&mut app, Which::Widget, 20, 10);
        let folded = seen.borrow().popup.unwrap();
        pick(&mut app, Item::Settings);
        let unfolded = seen.borrow().popup.unwrap();
        assert!(unfolded.h > folded.h && unfolded.bottom() == folded.bottom(), "grows upwards");
        assert!(app.popup.as_ref().unwrap().popup.menu.iter().all(|row| row.0 != Item::Shortcut), "no shortcut to offer here");

        pick(&mut app, Item::Vertical);
        assert!(widget().0.h > widget().0.w);
        pick(&mut app, Item::Mini);
        pick(&mut app, Item::ClickThrough);
        let (at, grip) = widget();
        let grip = grip.expect("only the grip takes the mouse");
        assert!(grip.h < at.h && grip.bottom() == at.h);
        click(&mut app, Which::Widget, grip.x + 3, grip.y + 3);
        assert_eq!(seen.borrow().popup, None, "the grip closes the popup");
        click(&mut app, Which::Widget, grip.x + 3, grip.y + 3);
        pick(&mut app, Item::Settings);
        pick(&mut app, Item::ClickThrough);
        assert_eq!(widget().1, None);

        pick(&mut app, Item::Lock);
        let locked = widget().0;
        app.handle(Input::Press(Which::Widget, 5, 5));
        app.handle(Input::Move(Which::Widget, -300, -300));
        app.handle(Input::Release(Which::Widget, -300, -300));
        app.tick();
        assert_eq!(widget().0.point(), locked.point(), "locked stays put");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn login_entries_are_quoted() {
        assert!(desktop_entry("/home/a b/x").contains("Exec=\"/home/a b/x\"\n"));
        assert!(desktop_entry("/a$b%c").contains("Exec=\"/a\\\\$b%%c\"\n"));
    }
}
