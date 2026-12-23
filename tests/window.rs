use hm_small::MainWindow;
use hm_small::headless::Headless;
use slint::ComponentHandle;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

/// A panel view fills the height, so it has to be laid out again.
#[test]
fn reports_a_new_height_of_the_view() {
    let mut headless = Headless::install(800, 600, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let count = Rc::new(Cell::new(0));
    let calls = count.clone();
    window.on_resized(move || calls.set(calls.get() + 1));
    headless.update();
    assert_eq!(window.get_view_height(), 544.0);

    let before = count.get();
    headless.resize(800, 480);
    headless.update();
    assert_eq!(window.get_view_height(), 424.0);
    assert!(count.get() > before);

    // A message above the view takes some of its height.
    let before = count.get();
    window.set_banner("Not connected".into());
    // It gets its place when the window is drawn.
    headless.save(&Path::new(env!("CARGO_TARGET_TMPDIR")).join("window.png")).unwrap();
    headless.update();
    assert!(window.get_view_height() < 424.0 && count.get() > before);
}
