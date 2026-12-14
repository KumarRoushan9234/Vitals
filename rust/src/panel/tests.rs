//! Drives the hidden widget and panel with real window messages, and saves pictures of them.
use super::*;
use crate::sensors::Reading;

fn save(window: Handle, name: &str) {
    let size = ui::window_rect(window);
    let mut pixels = Vec::new();
    unsafe {
        let screen = GetDC(0);
        ui::with_bitmap(screen, size.w, size.h, |dc| {
            let canvas = Canvas { dc };
            with(|app| if app.window == window { app.draw(&canvas) }
                      else if app.note_window() == Some(window) { app.draw_note(&canvas) }
                      else { draw(app, &canvas, false) });
            for y in (0..size.h).rev() {
                for x in 0..size.w {
                    let color = GetPixel(dc, x, y);
                    pixels.extend_from_slice(&[(color >> 16) as u8, (color >> 8) as u8, color as u8, 0]);
                }
            }
        });
        ReleaseDC(0, screen);
    }
    let mut file = b"BM".to_vec();
    for value in [54 + pixels.len() as u32, 0, 54, 40, size.w as u32, size.h as u32] { file.extend(value.to_le_bytes()); }
    file.extend([1, 0, 32, 0]);
    file.extend([0u8; 24]);
    file.extend(pixels);
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/shots");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{name}.bmp")), file).unwrap();
}

fn send(window: Handle, message: u32, wparam: usize, x: i32, y: i32) {
    unsafe { SendMessageW(window, message, wparam, (y as isize) << 16 | (x as isize & 0xFFFF)); }
}

fn press(window: Handle, x: i32, y: i32) {
    send(window, WM_LBUTTONDOWN, 0, x, y);
    send(window, WM_LBUTTONUP, 0, x, y);
}

fn settings<R>(read: impl FnOnce(&crate::logic::Settings) -> R) -> R { with(|app| read(&app.settings)).unwrap() }

fn row(panel: Handle, item: Item, x: i32) {
    let (px, py) = with(|app| {
        let y = app.panel.as_ref().unwrap().menu.iter().find(|(i, _)| *i == item).expect("row is shown").1;
        (app.theme.px(x), app.theme.px(y + ACTION / 2))
    }).unwrap();
    send(panel, WM_LBUTTONUP, 0, px, py);
}

fn feed(cpu: i32, gpu: i32, temp: i32, ram: i32) {
    widget::apply(Reading {
        cpu_percent: Some(cpu), cpu_ghz: Some(4.2), gpu_percent: Some(gpu), gpu_temp: Some(temp),
        ram_percent: Some(ram), ram_used_gb: Some(ram as f64 * 0.231), ..Reading::default()
    });
}

fn centre(area: Rect) -> (i32, i32) { (area.x + area.w / 2, area.y + area.h / 2) }

#[test]
fn widget_and_panel_respond_to_messages() {
    let file = std::env::current_exe().unwrap().with_file_name("settings.txt");
    let _ = std::fs::remove_file(&file);
    let window = widget::create(false);
    let corner = |w: Handle| { let r = ui::window_rect(w); (r.right(), r.bottom()) };
    let full = ui::window_rect(window);

    send(window, WM_MOUSEMOVE, 0, 30, 10); // shows the close and minimise buttons
    feed(12, 3, 45, 40);
    save(window, "h-calm");
    feed(72, 85, 78, 82);
    save(window, "h-warm");
    feed(100, 99, 92, 96);
    save(window, "h-hot");

    let before = corner(window);
    let (x, y) = centre(with(|app| app.minimise_area()).unwrap());
    press(window, x, y);
    assert!(settings(|s| s.mini), "minimise button");
    assert!(ui::window_rect(window).w < full.w);
    assert_eq!(corner(window), before, "mini keeps the corner");
    save(window, "h-mini");
    press(window, 5, 5);
    assert!(!settings(|s| s.mini), "a click on mini restores");
    assert_eq!(corner(window), before);

    let panel = open(false).unwrap();
    let closed_height = ui::window_rect(panel).h;
    with(|app| { let p = app.panel.as_mut().unwrap(); p.processes.sample(); p.samples = p.processes.sample(); });
    save(panel, "p-closed");
    row(panel, Item::Pc, 100);
    assert!(ui::window_rect(panel).h > closed_height, "This PC unfolds");
    save(panel, "p-pc");
    row(panel, Item::Settings, 100);
    save(panel, "p-settings");

    row(panel, Item::Opacity, CHIPS_LEFT + 2 * CHIP + CHIP / 2);
    assert_eq!(settings(|s| s.opacity), 70);
    row(panel, Item::Vertical, 100);
    assert!(settings(|s| s.vertical));
    save(window, "v-hot");
    row(panel, Item::Mini, 100);
    assert!(settings(|s| s.mini));
    save(window, "v-mini");
    row(panel, Item::Mini, 100);
    let through = || unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } & WS_EX_TRANSPARENT as isize != 0;
    row(panel, Item::ClickThrough, 100);
    assert!(settings(|s| s.click_through) && through());
    row(panel, Item::ClickThrough, 100);
    assert!(!through());

    row(panel, Item::Lock, 100);
    let pinned = settings(|s| s.pinned).expect("locked");
    press(window, 30, 30);
    assert_eq!(ui::window_rect(window).point(), pinned, "a locked widget does not move");
    let shown = || with(|app| app.panel.is_some()).unwrap();
    assert!(!shown(), "clicking a locked widget closes the popup");
    press(window, 30, 30);
    assert!(shown(), "and opens it again");

    // Clicking the tray icon takes focus from the popup, which closes it. The same click must not reopen it.
    let tray = |w: Handle| send(w, widget::TRAY_MESSAGE, 0, WM_LBUTTONUP as i32, 0);
    send(with(|app| app.panel.as_ref().unwrap().window).unwrap(), WM_ACTIVATE, 0, 0, 0);
    crate::panel::close(); // what the close it has just queued would do
    tray(window);
    assert!(!shown(), "the click that dismissed the popup does not bring it back");
    std::thread::sleep(std::time::Duration::from_millis(600));
    tray(window);
    assert!(shown(), "a later click does");
    crate::panel::close();

    let panel = open(false).unwrap();
    row(panel, Item::Settings, 100);
    row(panel, Item::Lock, 100);
    row(panel, Item::Reset, 100);
    assert!(settings(|s| s.free.is_none() && s.pinned.is_none()));
    row(panel, Item::Settings, 100);
    assert_eq!(ui::window_rect(panel).h, closed_height, "settings fold away");
    let saved = crate::logic::Settings::parse(&std::fs::read_to_string(&file).unwrap());
    assert!(saved.vertical && saved.opacity == 70 && !saved.click_through);

    send(panel, WM_KEYDOWN, 0x41, 0, 0);
    assert!(with(|app| app.panel.is_some()).unwrap(), "other keys leave it open");
    send(panel, WM_KEYDOWN, 0x1B, 0, 0);
    assert!(with(|app| app.panel.is_none()).unwrap(), "Esc closes it");

    // Click-through passes the mouse on everywhere except the grip, which opens the popup.
    for (mini, vertical) in [(false, false), (false, true), (true, false), (true, true)] {
        widget::reshape(|s| { s.mini = mini; s.vertical = vertical; });
        widget::set_click_through(true);
        let at = ui::window_rect(window);
        let (x, y) = centre(with(|app| app.grip_area()).unwrap());
        widget::follow_pointer(at.x + 5, at.y + 5);
        assert!(through(), "clicks pass through the readings (mini {mini}, vertical {vertical})");
        widget::follow_pointer(at.x + x, at.y + y);
        assert!(!through(), "the grip takes the mouse (mini {mini}, vertical {vertical})");
        save(window, &format!("through-{}-{}", mini as u8, vertical as u8));
        press(window, x, y);
        assert!(with(|app| app.panel.is_some()).unwrap(), "the grip opens the popup");
        assert_eq!(settings(|s| s.mini), mini, "and does nothing else");
        press(window, x, y);
        assert!(with(|app| app.panel.is_none()).unwrap(), "a second click closes it");
        widget::set_click_through(false);
        assert!(!through());
    }
    widget::reshape(|s| { s.mini = false; s.vertical = false; });

    // The cross only tucks the widget away; Vitals keeps running until Quit.
    let hidden = || with(|app| app.hidden).unwrap();
    let cross = || { let (x, y) = centre(with(|app| app.close_area()).unwrap()); press(window, x, y); };
    let tray = |message: u32| send(window, widget::TRAY_MESSAGE, 0, message as i32, 0);
    cross();
    assert!(hidden() && ui::window_rect(window).w > 0, "the cross hides the widget and keeps it alive");
    let note = with(|app| app.note_window()).unwrap().expect("a note says it is still running");
    let size = ui::window_rect(note);
    assert!(size.w > 0 && size.w < 400 && size.h < 80, "and it is small: {size:?}");
    save(note, "note");
    tray(WM_LBUTTONUP);
    assert!(!hidden() && with(|app| app.panel.is_none()).unwrap(), "a tray click brings back just the widget");
    assert!(with(|app| app.note_window()).unwrap().is_none(), "and the note goes away");
    cross();
    tray(WM_RBUTTONUP);
    assert!(hidden() && with(|app| app.panel.is_some()).unwrap(), "a tray right-click opens the popup");
    crate::panel::close();
    widget::reveal(); // what opening Vitals a second time does
    assert!(!hidden());

    let panel = open(false).unwrap();
    row(panel, Item::Quit, 100);
    assert_eq!(ui::window_rect(window).w, 0, "Quit ends it");
    let _ = std::fs::remove_file(&file);
}

// Animations only run when the widget is visible, so pretend it is and let its timers fire.
#[test]
fn animations_finish_and_stop() {
    let window = widget::create(false);
    let pump = |ms: u64| {
        let started = std::time::Instant::now();
        while started.elapsed().as_millis() < ms as u128 {
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                if GetMessageW(&mut message, 0, 0, 0) > 0 { DispatchMessageW(&message); }
            }
        }
    };
    unsafe { KillTimer(window, 1); } // no live readings during the test
    widget::reshape(|s| { s.mini = false; s.vertical = false; });
    with(|app| app.pretend_visible());
    feed(5, 5, 40, 30);
    pump(500);
    assert!(with(|app| app.is_still()).unwrap());

    let full = ui::window_rect(window);
    feed(80, 70, 70, 80);
    if ui::animations_enabled() { assert!(!with(|app| app.is_still()).unwrap(), "a jump glides"); }
    pump(700);
    assert!(with(|app| app.is_still()).unwrap(), "the glide ends");

    widget::reshape(|s| s.mini = true);
    pump(700);
    let mini = ui::window_rect(window);
    assert_eq!((mini.w, mini.h), with(|app| app.size()).unwrap(), "shrinks all the way");
    assert_eq!((mini.right(), mini.bottom()), (full.right(), full.bottom()), "and keeps the corner");
    widget::reshape(|s| s.mini = false);
    pump(700);
    assert_eq!(ui::window_rect(window), full);

    let file = std::env::current_exe().unwrap().with_file_name("settings.txt");
    let _ = std::fs::remove_file(file);
    unsafe { DestroyWindow(window); }
}
