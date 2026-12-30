use anyhow::{Context, Result, bail};
use haloha::app::{self, Shared};
use haloha::client::{self, Command, Event, Options};
use haloha::config::{Config, Display};
use haloha::demo::Demo;
use haloha::headless::Headless;
use haloha::MainWindow;
use slint::{ComponentHandle, LogicalSize, Timer};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

const HELP: &str = "Usage: haloha (--config <file> | --demo) [options]

  --view <path>          open this view first
  --screenshot <file>    write a PNG and exit, without opening a window
  --tap <x>,<y>          tap here before the screenshot; may be repeated
  --drag <x>,<y>,<x>,<y> drag before the screenshot, after all taps
  --light                use the light theme
  --language <code>      use this language, such as fr or pt-BR
  --keyboard             open a keyboard on the screen for text fields";

#[derive(Default)]
struct Args {
    config: Option<PathBuf>,
    demo: bool,
    view: Option<String>,
    screenshot: Option<PathBuf>,
    taps: Vec<(f32, f32)>,
    drag: Option<[f32; 4]>,
    light: bool,
    language: Option<String>,
    keyboard: bool,
}

fn parse_args() -> Result<Args> {
    let mut args = Args::default();
    let mut input = std::env::args().skip(1);
    while let Some(arg) = input.next() {
        let mut value = || input.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--config" => args.config = Some(value()?.into()),
            "--demo" => args.demo = true,
            "--view" => args.view = Some(value()?),
            "--screenshot" => args.screenshot = Some(value()?.into()),
            "--light" => args.light = true,
            "--language" => args.language = Some(value()?),
            "--keyboard" => args.keyboard = true,
            "--tap" => {
                let text = value()?;
                let (x, y) = text.split_once(',').context("--tap needs x,y")?;
                args.taps.push((x.trim().parse()?, y.trim().parse()?));
            }
            "--drag" => {
                let numbers = value()?.split(',').map(|n| n.trim().parse()).collect::<Result<Vec<f32>, _>>()?;
                args.drag = Some(numbers.try_into().ok().context("--drag needs x,y,x,y")?);
            }
            "--help" | "-h" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            other => bail!("unknown option {other}\n\n{HELP}"),
        }
    }
    if args.demo == args.config.is_some() {
        bail!("choose either --config or --demo\n\n{HELP}");
    }
    Ok(args)
}

/// Settings that make the system return freed memory at once. Every frame and
/// every image needs large blocks for a short time, and macOS would keep them:
/// that was 212 MB instead of 56 MB for a view with six photos.
#[cfg(target_os = "macos")]
const MEMORY: &[(&str, &str)] = &[("MallocLargeCache", "0")];
/// The same for glibc, which otherwise raises its limit for returning blocks.
#[cfg(target_os = "linux")]
const MEMORY: &[(&str, &str)] = &[("MALLOC_MMAP_THRESHOLD_", "131072"), ("MALLOC_ARENA_MAX", "2")];
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const MEMORY: &[(&str, &str)] = &[];

/// The settings are only read when a program starts, so it starts again once.
/// Existing values are kept. If this fails, only more memory is used.
fn save_memory() {
    #[cfg(unix)]
    if MEMORY.iter().any(|(name, _)| std::env::var_os(name).is_none())
        && let Ok(program) = std::env::current_exe()
    {
        use std::os::unix::process::CommandExt;
        let mut command = std::process::Command::new(program);
        command.args(std::env::args_os().skip(1));
        for (name, value) in MEMORY.iter().filter(|(name, _)| std::env::var_os(name).is_none()) {
            command.env(name, value);
        }
        // Replaces this program, and only returns on failure.
        let _ = command.exec();
    }
}

fn main() -> Result<()> {
    save_memory();
    let args = parse_args()?;
    let config = args.config.as_deref().map(Config::load).transpose()?;
    let mut display = config.as_ref().map(|c| c.display.clone()).unwrap_or_else(|| Display {
        width: 1280,
        height: 800,
        ..Default::default()
    });
    if args.view.is_some() {
        display.view = args.view.clone();
    }
    display.keyboard |= args.keyboard;
    if let Some(language) = &args.language {
        display.language = language.clone();
    }
    if args.light {
        display.theme = haloha::config::Theme::Light;
    }

    let headless = args
        .screenshot
        .as_ref()
        .map(|_| Headless::install(display.width, display.height, 2))
        .transpose()?;
    let window = MainWindow::new()?;
    if headless.is_some() {
        window.show()?;
    } else {
        window.set_start_width(display.width as f32);
        window.set_start_height(display.height as f32);
        window.window().set_size(LogicalSize::new(display.width as f32, display.height as f32));
        window.window().set_fullscreen(display.fullscreen);
    }

    if let Some(advice) = haloha::letters::missing_font(&display.language) {
        eprintln!("{advice}");
    }

    // Events wait here until the UI thread takes them all in one step.
    let (event_tx, event_rx) = mpsc::channel::<Event>();
    let app = match config {
        Some(config) => {
            let (command_tx, command_rx) = unbounded_channel();
            let app = app::start(&window, &display, move |command| {
                let _ = command_tx.send(command);
            });
            let options = Options {
                token: config.token()?,
                url: config.home_assistant.url,
                language: display.language.clone(),
                dashboard: display.dashboard.clone(),
            };
            spawn_client(options, event_tx, command_rx, headless.is_none())?;
            app
        }
        None => {
            let (demo, events) = Demo::start();
            for event in events {
                event_tx.send(event)?;
            }
            app::start(&window, &display, move |command: Command| {
                for event in demo.answer(&command) {
                    let _ = event_tx.send(event);
                }
                wake();
            })
        }
    };

    if let (Some(headless), Some(path)) = (&headless, &args.screenshot) {
        settle(headless, &app, &event_rx);
        for (index, (x, y)) in args.taps.iter().enumerate() {
            headless.tap(*x, *y);
            // The same place twice is a double tap.
            if args.taps.get(index + 1) == Some(&(*x, *y)) {
                continue;
            }
            settle(headless, &app, &event_rx);
        }
        if let Some([x1, y1, x2, y2]) = args.drag {
            headless.press(x1, y1);
            // Long enough to reach a slider, and short enough to scroll.
            std::thread::sleep(Duration::from_millis(120));
            headless.update();
            for step in 1..=10 {
                let share = step as f32 / 10.0;
                headless.move_to(x1 + (x2 - x1) * share, y1 + (y2 - y1) * share);
                headless.update();
            }
            headless.release(x2, y2);
            settle(headless, &app, &event_rx);
        }
        return headless.save(path);
    }

    install_waker(app.clone(), event_rx);
    wake();
    let _clock = app::start_clock(&app);
    window.run()?;
    Ok(())
}

fn spawn_client(
    options: Options,
    events: mpsc::Sender<Event>,
    commands: UnboundedReceiver<Command>,
    has_event_loop: bool,
) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let scheduled = Arc::new(Mutex::new(false));
    std::thread::Builder::new().name("home-assistant".into()).spawn(move || {
        runtime.block_on(client::run(
            options,
            |event| {
                let _ = events.send(event);
                let mut waiting = scheduled.lock().expect("lock");
                if has_event_loop && !*waiting {
                    *waiting = true;
                    let scheduled = scheduled.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        *scheduled.lock().expect("lock") = false;
                        wake();
                    });
                }
            },
            commands,
        ));
    })?;
    Ok(())
}

thread_local! {
    static WAKER: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

fn install_waker(app: Shared, events: mpsc::Receiver<Event>) {
    WAKER.set(Some(Rc::new(move || drain(&app, &events))));
}

/// Handle waiting events soon. The short delay joins bursts into one update
/// and lets a running callback finish first.
fn wake() {
    Timer::single_shot(Duration::from_millis(16), || {
        if let Some(waker) = WAKER.with_borrow(Clone::clone) {
            waker();
        }
    });
}

fn drain(app: &Shared, events: &mpsc::Receiver<Event>) {
    let mut app = app.borrow_mut();
    let mut changed = false;
    while let Ok(event) = events.try_recv() {
        if let Some(event) = app.show_frame(event) {
            app.handle(event);
            changed = true;
        }
    }
    if changed {
        app.refresh();
    }
}

/// Process events until none has arrived for a moment.
fn settle(headless: &Headless, app: &Shared, events: &mpsc::Receiver<Event>) {
    let quiet = Duration::from_millis(1200);
    let start = Instant::now();
    let mut last = start;
    // A busy home may never be quiet, so there is a limit.
    while last.elapsed() < quiet && start.elapsed() < Duration::from_secs(20) {
        if let Ok(event) = events.recv_timeout(Duration::from_millis(50)) {
            // A camera never comes to an end.
            let more = app.borrow_mut().show_frame(event);
            if let Some(event) = more {
                app.borrow_mut().handle(event);
                app.borrow_mut().refresh();
                last = Instant::now();
            }
        }
        headless.update();
    }
}
