use haloha::config::{Config, Theme};
use haloha::headless::Headless;
use haloha::{MainWindow, setup};
use slint::platform::Key;
use slint::{ComponentHandle, Model, SharedString};
use std::time::Duration;

/// The first start on a device without a file for the settings.
#[test]
fn asks_shows_the_demo_and_connects() {
    let folder = std::env::temp_dir().join(format!("haloha-first-start-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let headless = Headless::install(960, 600, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    setup::start(&window, folder.clone(), "en");
    let wait = || {
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(20));
            headless.update();
        }
    };
    let back = || {
        headless.key(&SharedString::from(Key::Back));
        wait();
    };
    wait();
    assert!(window.get_setup().open && !window.get_setup().running);
    // There is nothing behind it yet.
    back();
    assert!(window.get_setup().open);

    // Without an address, it stays and says why.
    let (demo, connect) = ((540.0, 391.0), (652.0, 391.0));
    headless.tap(connect.0, connect.1);
    wait();
    assert_eq!(window.get_setup().problem, "This is not an address.");
    assert!(!folder.exists());
    // The message has moved the buttons down.
    headless.tap(demo.0, demo.1 + 33.0);
    wait();
    assert!(!window.get_setup().open);
    assert!(window.get_tabs().row_count() > 5);

    // Back closes a window first, and then opens the settings, which it closes again.
    headless.tap(150.0, 188.0);
    wait();
    assert!(window.get_details_open());
    back();
    assert!(!window.get_details_open() && !window.get_setup().open);
    back();
    assert!(window.get_setup().open && window.get_setup().running);
    back();
    assert!(!window.get_setup().open);

    back();
    headless.tap(420.0, 150.0);
    headless.key("127.0.0.1:1");
    headless.tap(420.0, 222.0);
    headless.key("secret");
    headless.tap(664.0, 335.0);
    headless.tap(connect.0, connect.1);
    wait();
    assert_eq!(window.get_setup().problem, "");
    assert!(!window.get_setup().open);
    let config = Config::load(&folder.join("config.toml")).unwrap();
    assert_eq!((config.home_assistant.url.as_str(), config.display.theme), ("http://127.0.0.1:1", Theme::Light));
    assert_eq!(std::fs::read_to_string(folder.join("ha_token")).unwrap(), "secret");
    std::fs::remove_dir_all(&folder).unwrap();
}
