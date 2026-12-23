use hm_small::headless::Headless;
use hm_small::{Item, Kind, MainWindow, Slide};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

/// A slider changes with a tap or by moving sideways; moving up scrolls.
#[test]
fn slides_sideways_only() {
    let headless = Headless::install(400, 300, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let slide = Slide { max: 100.0, step: 1.0, has_value: true, value: 20.0, target: 1, ..Default::default() };
    let item = Item { kind: Kind::Slide, x: 100.0, y: 100.0, w: 200.0, h: 42.0, slide, ..Default::default() };
    window.set_items(ModelRc::new(VecModel::from(vec![item])));
    window.set_content_height(900.0);
    let values = Rc::new(RefCell::new(vec![]));
    let seen = values.clone();
    window.on_set_dial(move |_, _, value| seen.borrow_mut().push(value));
    headless.update();
    let y = 300.0 - window.get_view_height() + 120.0;

    headless.tap(150.0, y);
    assert_eq!(values.take(), [25.0]);

    // A touch reaches the slider after 100 ms, when it is not a scroll.
    headless.press(150.0, y);
    std::thread::sleep(Duration::from_millis(120));
    headless.update();
    headless.move_to(200.0, y + 3.0);
    headless.move_to(250.0, y + 20.0);
    assert!(values.borrow().is_empty(), "sends only when it is let go");
    headless.release(250.0, y + 20.0);
    assert_eq!(values.take(), [75.0]);

    let picture = |name: &str| {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        headless.save(&path).unwrap();
        std::fs::read(path).unwrap()
    };
    let before = picture("slider-before.png");
    headless.press(150.0, y);
    std::thread::sleep(Duration::from_millis(120));
    headless.update();
    headless.move_to(152.0, y - 20.0);
    headless.move_to(152.0, y - 60.0);
    headless.release(152.0, y - 60.0);
    assert!(values.take().is_empty());
    assert!(before != picture("slider-after.png"), "the page has moved");
}
