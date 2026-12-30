use anyhow::{Context, Result, bail};
use haloha::MainWindow;
use haloha::app::Shared;
use haloha::client::Event;
use haloha::config::{Config, Display};
use haloha::headless::Headless;
use haloha::run;
use slint::{ComponentHandle, LogicalSize};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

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

    let (app, event_rx) = run::start(&window, &display, config.as_ref(), headless.is_none())?;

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

    let _clock = run::follow(app, event_rx);
    window.run()?;
    Ok(())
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
