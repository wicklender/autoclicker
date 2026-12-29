//! The window shown when theclicker is started without a subcommand.

mod child;
mod settings;

use std::{fs, path::PathBuf, time::Duration};

use fltk::{
    app,
    button::{Button, CheckButton},
    dialog,
    enums::{Align, Color, Event, Key},
    frame::Frame,
    input::IntInput,
    menu::Choice,
    output::{self, MultilineOutput},
    prelude::*,
    window::Window,
};
use input_linux::EventKind;
use theclicker::{Capture, CaptureStatus, InputDevice, key_label, timing};

use child::Engine;
use settings::{BIND_NAMES, Settings, menu_label, parse_us};

const WIDTH: i32 = 500;
const HEIGHT: i32 = 630;
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(10);
const ERROR_LINES: usize = 12;
const NOT_BOUND: &str = "not bound";

#[derive(Clone, Copy)]
enum Msg {
    Refresh,
    Capture(usize),
    Clear(usize),
    Start,
    Stop,
    Escape,
    Quit,
}

struct BindRow {
    code: Option<u16>,
    value: output::Output,
    capture: Button,
    clear: Button,
}

struct Gui {
    debug: bool,
    /// Device paths, in the same order as the menu entries.
    devices: Vec<PathBuf>,
    menu: Choice,
    refresh: Button,
    legacy: CheckButton,
    rows: Vec<BindRow>,
    hold_mode: CheckButton,
    grab: CheckButton,
    interval: IntInput,
    hold: IntInput,
    jitter: IntInput,
    beep: CheckButton,
    start: Button,
    stop: Button,
    status: output::Output,
    errors: MultilineOutput,
    capture: Option<(usize, Capture)>,
    engine: Option<Engine>,
}

pub fn run(debug: bool, beep: bool) {
    let has_display = ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    if !has_display {
        eprintln!("No display found. Use `theclicker run` or `run-legacy`; see --help.");
        std::process::exit(1);
    }

    let _app = app::App::default().with_scheme(app::Scheme::Gtk);
    let (sender, receiver) = app::channel::<Msg>();

    let mut window = Window::default()
        .with_size(WIDTH, HEIGHT)
        .with_label("TheClicker");
    window.set_xclass("theclicker");
    let mut gui = Gui::build(sender, debug, beep);
    window.end();
    window.set_callback(move |_| {
        // FLTK also calls this for Escape, which must not close the window.
        if app::event() == Event::Close {
            sender.send(Msg::Quit);
        } else if app::event_key() == Key::Escape {
            sender.send(Msg::Escape);
        }
    });
    window.show();

    gui.refresh_devices();
    // Opening /dev/uinput creates nothing until a device is configured.
    if let Err(err) = fs::OpenOptions::new().write(true).open("/dev/uinput") {
        gui.add_error(&format!(
            "Cannot open /dev/uinput: {err}. See README: Permissions."
        ));
    }
    gui.update_enabled();

    while window.shown() {
        let seconds = if gui.capture.is_some() {
            0.02
        } else if gui.engine.is_some() {
            0.1
        } else {
            1.0
        };
        // An error here only means the wait was interrupted.
        let _ = app::wait_for(seconds);

        while let Some(msg) = receiver.recv() {
            if matches!(msg, Msg::Quit) {
                // Release the device and kill the child before closing.
                gui.capture = None;
                gui.engine = None;
                window.hide();
            } else {
                gui.handle(msg);
            }
        }
        gui.poll_capture();
        gui.poll_engine();
    }
}

impl Gui {
    fn build(sender: app::Sender<Msg>, debug: bool, beep: bool) -> Self {
        label(10, 10, 60, 28, "Device");
        let menu = Choice::default().with_pos(70, 10).with_size(340, 28);
        let refresh = button(420, 10, 70, 28, "Refresh", sender, Msg::Refresh);
        let mut legacy = check(
            10,
            44,
            480,
            "Legacy PS/2 mode (left/right toggle, middle locks)",
        );
        legacy.emit(sender, Msg::Refresh);

        let rows: Vec<BindRow> = BIND_NAMES
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let y = 80 + 32 * index as i32;
                label(10, y, 95, 28, name);
                let mut value = output::Output::default()
                    .with_pos(110, y)
                    .with_size(220, 28);
                value.set_value(NOT_BOUND);
                BindRow {
                    code: None,
                    value,
                    capture: button(340, y, 80, 28, "Capture", sender, Msg::Capture(index)),
                    clear: button(425, y, 65, 28, "Clear", sender, Msg::Clear(index)),
                }
            })
            .collect();

        let hold_mode = check(10, 212, 240, "Hold mode (click while held)");
        let grab = check(260, 212, 230, "Grab mode");
        let mut warning = Frame::default()
            .with_pos(10, 240)
            .with_size(480, 48)
            .with_label(
                "Warning: grab mode can softlock you if the desktop ignores the virtual \
                 device. Keep a second mouse or keyboard at hand to press Stop.",
            );
        warning.set_align(Align::Left | Align::Inside | Align::Wrap);
        warning.set_label_color(Color::from_rgb(160, 70, 0));
        warning.set_label_size(12);

        label(10, 294, 340, 28, "Interval µs (after release, before next press)");
        let interval = number(360, 294, timing::DEFAULT_INTERVAL_US);
        label(10, 326, 340, 28, "Hold µs (press to release)");
        let hold = number(360, 326, 0);
        label(10, 358, 340, 28, "Jitter µs (std. dev. of the interval)");
        let jitter = number(360, 358, 0);
        let mut hint = Frame::default()
            .with_pos(10, 390)
            .with_size(480, 20)
            .with_label("Interval + hold ≥ 100 µs. Some programs miss clicks below 25000 µs.");
        hint.set_align(Align::Left | Align::Inside);
        hint.set_label_size(12);

        let mut beep_check = check(10, 414, 200, "Beep on changes");
        beep_check.set_value(beep);

        let start = button(10, 442, 235, 34, "Start", sender, Msg::Start);
        let stop = button(255, 442, 235, 34, "Stop", sender, Msg::Stop);
        let status = output::Output::default()
            .with_pos(10, 486)
            .with_size(480, 28);
        let mut errors = MultilineOutput::default()
            .with_pos(10, 520)
            .with_size(480, 100);
        errors.set_wrap(true);
        errors.set_text_size(12);

        Self {
            debug,
            devices: Vec::new(),
            menu,
            refresh,
            legacy,
            rows,
            hold_mode,
            grab,
            interval,
            hold,
            jitter,
            beep: beep_check,
            start,
            stop,
            status,
            errors,
            capture: None,
            engine: None,
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Refresh => self.refresh_devices(),
            Msg::Capture(index) => self.toggle_capture(index),
            Msg::Clear(index) => self.set_binding(index, None),
            Msg::Start => self.start(),
            Msg::Stop => self.stop(),
            Msg::Escape => {
                if self.capture.take().is_some() {
                    self.set_status("Capture cancelled.");
                }
            }
            // Handled by the event loop.
            Msg::Quit => {}
        }
        self.update_enabled();
    }

    fn selected_device(&self) -> Option<PathBuf> {
        let index = usize::try_from(self.menu.value()).ok()?;
        self.devices.get(index).cloned()
    }

    fn refresh_devices(&mut self) {
        let selected = self.selected_device();
        self.menu.clear();
        self.devices.clear();
        for (path, name) in list_devices(self.legacy.value()) {
            self.menu.add_choice(&name);
            self.devices.push(path);
        }
        let keep = selected.and_then(|path| self.devices.iter().position(|p| *p == path));
        self.menu.set_value(keep.map_or(-1, |index| index as i32));
        self.menu.redraw();

        if self.devices.is_empty() {
            self.report(
                "No readable input devices.",
                "Check that you can read /dev/input. See README: Permissions.",
            );
        } else {
            self.set_status("Ready. Choose a device.");
        }
    }

    fn set_binding(&mut self, index: usize, code: Option<u16>) {
        let row = &mut self.rows[index];
        row.code = code;
        let text = code.map_or_else(|| NOT_BOUND.to_owned(), key_label);
        row.value.set_value(&text);
    }

    fn toggle_capture(&mut self, index: usize) {
        // The same button cancels; dropping the capture releases the device.
        if self.capture.take().is_some() {
            self.set_status("Capture cancelled.");
            return;
        }
        if self.engine.is_some() {
            return;
        }
        let Some(path) = self.selected_device() else {
            self.set_status("Choose a device first.");
            return;
        };
        match Capture::start(path, CAPTURE_TIMEOUT) {
            Ok(capture) => {
                self.errors.set_value("");
                self.capture = Some((index, capture));
            }
            Err(err) => self.report("Cannot open the device.", &err),
        }
    }

    fn poll_capture(&mut self) {
        let Some((index, capture)) = &mut self.capture else {
            return;
        };
        let index = *index;
        let seconds = capture.remaining().as_secs() + 1;
        let status = capture.poll();
        let name = BIND_NAMES[index];

        let message = match status {
            CaptureStatus::Waiting => {
                self.set_status(&format!(
                    "{name}: press and release a key or button ({seconds} s, Esc cancels)"
                ));
                return;
            }
            CaptureStatus::Captured(code) => {
                self.set_binding(index, Some(code));
                format!("{name} bound to {}.", key_label(code))
            }
            CaptureStatus::Rejected(code) => {
                format!("{} is blacklisted; nothing was bound.", key_label(code))
            }
            CaptureStatus::TimedOut => "Capture timed out.".to_owned(),
            CaptureStatus::Failed(err) => {
                self.add_error(&err);
                "Capture failed.".to_owned()
            }
        };
        self.capture = None;
        self.set_status(&message);
        self.update_enabled();
    }

    fn settings(&self) -> Result<Settings, String> {
        let device = self.selected_device().ok_or("choose a device first")?;
        let settings = Settings {
            device: device.to_string_lossy().into_owned(),
            legacy: self.legacy.value(),
            binds: std::array::from_fn(|index| self.rows[index].code),
            hold_mode: self.hold_mode.value(),
            grab: self.grab.value(),
            interval_us: parse_us("Interval", &self.interval.value())?,
            hold_us: parse_us("Hold", &self.hold.value())?,
            jitter_us: parse_us("Jitter", &self.jitter.value())?,
            beep: self.beep.value(),
            debug: self.debug,
        };
        settings.check()?;
        Ok(settings)
    }

    fn start(&mut self) {
        if self.engine.is_some() || self.capture.is_some() {
            return;
        }
        self.errors.set_value("");
        let settings = match self.settings() {
            Ok(settings) => settings,
            Err(err) => {
                // Too long for the one-line status field.
                self.report("Not started. See below.", &err);
                return;
            }
        };
        match Engine::start(&settings.to_args(), self.debug) {
            Ok(engine) => {
                self.engine = Some(engine);
                self.set_status("Running.");
            }
            Err(err) => self.report("Cannot start the clicker.", &err.to_string()),
        }
    }

    fn stop(&mut self) {
        if let Some(mut engine) = self.engine.take() {
            engine.stop();
            self.set_status("Stopped.");
        }
    }

    fn poll_engine(&mut self) {
        let Some(engine) = &mut self.engine else {
            return;
        };
        // Check for exit first: once it has exited, all its output is queued.
        let exit = engine.finished();
        let messages: Vec<child::Output> = std::iter::from_fn(|| engine.try_recv()).collect();

        for message in messages {
            match message {
                child::Output::Beep => dialog::beep(dialog::BeepType::Default),
                child::Output::Active(line) => {
                    let line = line.trim_end();
                    let none = if line.ends_with(':') { " none" } else { "" };
                    self.set_status(&format!("Running. {line}{none}"));
                }
                child::Output::Error(line) => self.add_error(&line),
            }
        }

        if let Some(status) = exit {
            self.engine = None;
            let text = match status.code() {
                Some(0) => "Clicker stopped.".to_owned(),
                Some(code) => format!("Clicker failed (exit code {code}). See below."),
                None => "Clicker was killed by a signal.".to_owned(),
            };
            self.set_status(&text);
            self.update_enabled();
        }
    }

    fn update_enabled(&mut self) {
        let running = self.engine.is_some();
        let capturing = self.capture.as_ref().map(|(index, _)| *index);
        let idle = !running && capturing.is_none();
        let bindable = idle && !self.legacy.value();

        set_active(&mut self.menu, idle);
        set_active(&mut self.refresh, idle);
        set_active(&mut self.legacy, idle);
        for (index, row) in self.rows.iter_mut().enumerate() {
            let cancels = capturing == Some(index);
            row.capture
                .set_label(if cancels { "Cancel" } else { "Capture" });
            set_active(&mut row.capture, bindable || cancels);
            set_active(&mut row.clear, bindable && row.code.is_some());
        }
        set_active(&mut self.hold_mode, bindable);
        set_active(&mut self.grab, bindable);
        for input in [&mut self.interval, &mut self.hold, &mut self.jitter] {
            set_active(input, idle);
        }
        set_active(&mut self.beep, idle);
        set_active(&mut self.start, idle);
        set_active(&mut self.stop, running);
    }

    fn set_status(&mut self, text: &str) {
        if self.status.value() != text {
            self.status.set_value(text);
        }
    }

    fn add_error(&mut self, line: &str) {
        let mut text = self.errors.value();
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(line);
        let lines: Vec<&str> = text.lines().collect();
        let first = lines.len().saturating_sub(ERROR_LINES);
        self.errors.set_value(&lines[first..].join("\n"));
    }

    fn report(&mut self, status: &str, detail: &str) {
        self.set_status(status);
        self.add_error(detail);
    }
}

/// Devices usable in the chosen mode, ordered by node number.
fn list_devices(legacy: bool) -> Vec<(PathBuf, String)> {
    let prefix = if legacy { "mouse" } else { "event" };
    let mut found: Vec<(u32, PathBuf, String)> = InputDevice::devices()
        .into_iter()
        .filter_map(|device| {
            let number: u32 = device.filename.strip_prefix(prefix)?.parse().ok()?;
            let usable = legacy
                || device
                    .handler
                    .event_bits()
                    .is_ok_and(|bits| bits.get(EventKind::Key));
            if !usable {
                return None;
            }

            let suffix = format!("-{}", device.filename);
            let name = device
                .name
                .strip_suffix(suffix.as_str())
                .unwrap_or(&device.name);
            let name = name.trim_end_matches('\0').trim();
            let name = if name.is_empty() { "Legacy mouse" } else { name };
            // The node name keeps every entry unique; FLTK merges duplicates.
            let text = menu_label(&format!("{name} ({})", device.filename));
            Some((number, device.path, text))
        })
        .collect();
    found.sort_by_key(|entry| entry.0);
    found
        .into_iter()
        .map(|(_, path, text)| (path, text))
        .collect()
}

fn label(x: i32, y: i32, width: i32, height: i32, text: &str) {
    let mut frame = Frame::default()
        .with_pos(x, y)
        .with_size(width, height)
        .with_label(text);
    frame.set_align(Align::Left | Align::Inside);
}

fn button(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    text: &str,
    sender: app::Sender<Msg>,
    msg: Msg,
) -> Button {
    let mut button = Button::default()
        .with_pos(x, y)
        .with_size(width, height)
        .with_label(text);
    button.emit(sender, msg);
    button
}

fn check(x: i32, y: i32, width: i32, text: &str) -> CheckButton {
    CheckButton::default()
        .with_pos(x, y)
        .with_size(width, 24)
        .with_label(text)
}

fn number(x: i32, y: i32, value: u64) -> IntInput {
    let mut input = IntInput::default().with_pos(x, y).with_size(130, 28);
    input.set_value(&value.to_string());
    input
}

fn set_active(widget: &mut impl WidgetExt, active: bool) {
    if active {
        widget.activate();
    } else {
        widget.deactivate();
    }
}
