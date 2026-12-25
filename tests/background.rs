use haloha::headless::Headless;
use haloha::{Backdrop, Gradient, MainWindow, Tint};
use slint::{Color, ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer};
use std::path::Path;

/// A background moves with the page, unless it is fixed, and stays behind the header.
#[test]
fn backgrounds_are_behind_the_page() {
    let headless = Headless::install(400, 300, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    window.set_show_header(false);
    window.set_content_height(900.0);
    // Red above, and green from 150 on.
    let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(4, 900);
    for (i, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        *pixel = if i / 4 < 150 { Rgb8Pixel { r: 255, g: 0, b: 0 } } else { Rgb8Pixel { r: 0, g: 255, b: 0 } };
    }
    let picture = Image::from_rgb8(pixels);
    let backdrop = |fixed: bool| Backdrop {
        shown: true,
        fixed,
        height: 900.0,
        opacity: 1.0,
        color: Color::from_rgb_u8(0, 0, 255),
        picture: picture.clone(),
        w: 200.0,
        h: 900.0,
        ..Default::default()
    };
    let at = |x: u32, y: u32| {
        headless.update();
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("background.png");
        headless.save(&path).unwrap();
        image::open(path).unwrap().into_rgb8().get_pixel(x, y).0
    };
    window.set_backdrop(backdrop(false));
    assert_eq!((at(100, 100), at(100, 200), at(300, 100)), ([255, 0, 0], [0, 255, 0], [0, 0, 255]));
    let mut dimmed = backdrop(true);
    let tint = |at: f32| Tint { color: Color::from_rgb_u8(0, 0, 0), at };
    dimmed.over = Gradient { kind: 1, angle: 180.0, a: tint(0.0), b: tint(1.0), c: tint(1.0), d: tint(1.0), e: tint(1.0) };
    window.set_backdrop(dimmed);
    assert_eq!(at(100, 100), [0, 0, 0]);
    window.set_backdrop(Backdrop::default());
    let empty = at(100, 100);
    assert_eq!(empty, at(300, 200));
    assert_ne!(empty, [0, 0, 255]);
}
