//! Starts HAloha as an app. Everything else is the same as on other systems.
#![cfg(target_os = "android")]

use haloha::MainWindow;
use slint::ComponentHandle;
use slint::android::AndroidApp;
use slint::android::android_activity::WindowManagerFlags;

// Android looks for this name.
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    // A tablet on the wall stays on. Its own settings decide how bright it is.
    // The bar with the time and the battery would cover the views.
    app.set_window_flags(WindowManagerFlags::KEEP_SCREEN_ON | WindowManagerFlags::FULLSCREEN, WindowManagerFlags::empty());
    let folder = app.internal_data_path().expect("every app has a folder");
    let config = app.config();
    let language = language(config.language().as_deref(), config.country().as_deref());
    slint::android::init(app).expect("the first and only start");
    let window = MainWindow::new().expect("a window");
    haloha::setup::start(&window, folder, &language);
    window.run().expect("the window stays open");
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
