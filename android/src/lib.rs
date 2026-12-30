//! Starts HAloha as an app. Everything else is the same as on other systems.
#![cfg(target_os = "android")]

mod home;

use haloha::{MainWindow, Typing};
use haloha::setup::Autostart;
use slint::{ComponentHandle, Global};
use slint::android::AndroidApp;
use slint::android::android_activity::WindowManagerFlags;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static RUNS: AtomicBool = AtomicBool::new(false);

// Android looks for this name.
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    // As the home screen it is another window than as an app, but there can only be one. The
    // system starts the one that is wanted again, in a new process.
    if RUNS.swap(true, Ordering::SeqCst) {
        std::process::exit(0);
    }
    restart_after_errors();
    // A tablet on the wall stays on. Its own settings decide how bright it is.
    // The bar with the time and the battery would cover the views.
    app.set_window_flags(WindowManagerFlags::KEEP_SCREEN_ON | WindowManagerFlags::FULLSCREEN, WindowManagerFlags::empty());
    let folder = app.internal_data_path().expect("every app has a folder");
    let config = app.config();
    let language = language(config.language().as_deref(), config.country().as_deref());
    let (asked, changed) = (app.clone(), app.clone());
    let autostart = Autostart { on: Box::new(move || home::is_on(&asked)), set: Box::new(move |on| home::set(&changed, on)) };
    slint::android::init(app).expect("the first and only start");
    let window = MainWindow::new().expect("a window");
    Typing::get(&window).set_native(true);
    haloha::setup::start(&window, folder, &language, Some(autostart));
    window.run().expect("the window stays open");
    // The next start needs a new process.
    std::process::exit(0);
}

/// After a crash, Android forgets that this is the home screen, and asks. If the app just ends,
/// it starts again. An error soon after the start could come again each time, so that one is a crash.
fn restart_after_errors() {
    let start = Instant::now();
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |error| {
        usual(error);
        if start.elapsed() > Duration::from_secs(60) {
            std::process::exit(1);
        }
    }));
}

/// The name that Home Assistant has for the language of the system.
fn language(language: Option<&str>, country: Option<&str>) -> String {
    match (language.unwrap_or("en"), country) {
        ("zh", Some("TW" | "HK" | "MO")) => "zh-Hant".into(),
        ("zh", _) => "zh-Hans".into(),
        ("pt", Some("BR")) => "pt-BR".into(),
        ("es", Some(country)) if country != "ES" => "es-419".into(),
        ("en", Some("GB")) => "en-GB".into(),
        // Old names that Android still uses.
        ("iw", _) => "he".into(),
        ("in", _) => "id".into(),
        ("no", _) => "nb".into(),
        (other, _) => other.into(),
    }
}
