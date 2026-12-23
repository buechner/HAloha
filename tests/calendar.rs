use hm_small::headless::Headless;
use hm_small::{Hit, Item, Kind, MainWindow};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

fn model<T: Clone + 'static>(list: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(list))
}

/// A list inside of a card scrolls by itself, and its entries can be tapped.
#[test]
fn scrolls_a_list_and_enters_a_code() {
    let headless = Headless::install(400, 300, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let hits = (0..10).map(|i| Hit { x: 0.0, y: i as f32 * 44.0, w: 300.0, h: 44.0, radius: 0.0 }).collect();
    let list = Item { kind: Kind::Canvas, x: 0.0, y: 0.0, w: 300.0, h: 150.0, tall: 440.0, hits: model(hits), ..Default::default() };
    let code = Item { kind: Kind::Code, x: 0.0, y: 160.0, w: 150.0, h: 56.0, value: "12".into(), ..Default::default() };
    window.set_items(model(vec![code.clone()]));
    window.set_above_items(model(vec![list]));
    window.set_content_height(900.0);
    let taps = Rc::new(RefCell::new(vec![]));
    let seen = taps.clone();
    window.on_control(move |item, part| seen.borrow_mut().push((item, part)));
    let typed = Rc::new(RefCell::new(vec![]));
    let seen = typed.clone();
    window.on_typed(move |item, text| seen.borrow_mut().push((item, text.to_string())));
    headless.update();
    let top = 300.0 - window.get_view_height();

    headless.tap(50.0, top + 60.0);
    assert_eq!(taps.take(), [(1, 1)]);

    headless.press(50.0, top + 120.0);
    std::thread::sleep(Duration::from_millis(120));
    headless.update();
    for step in 1..=11 {
        headless.move_to(50.0, top + 120.0 - 10.0 * step as f32);
    }
    headless.release(50.0, top + 10.0);
    std::thread::sleep(Duration::from_millis(400));
    headless.update();
    assert!(taps.take().is_empty(), "a scroll is no tap");
    assert_eq!(window.get_scroll_y(), 0.0, "the page stays");
    headless.tap(50.0, top + 60.0);
    assert!(taps.take()[0].1 > 1, "the list has moved");

    headless.key("9");
    assert!(typed.take().is_empty(), "the field waits for a tap");
    // Digits from the keypad and from a keyboard go into the same field.
    headless.tap(50.0, top + 190.0);
    headless.key("3");
    assert_eq!(typed.take(), [(0, "123".to_string())]);
    window.get_items().set_row_data(0, Item { value: "".into(), ..code });
    headless.update();
    headless.key("7");
    assert_eq!(typed.take(), [(0, "7".to_string())]);
}
