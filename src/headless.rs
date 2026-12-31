//! Renders the window into a PNG file without a display, for tests and docs.

use anyhow::{Context, Result};
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
use slint::platform::{Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{LogicalPosition, PhysicalSize};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

struct HeadlessPlatform {
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
}

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
}

pub struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    size: (u32, u32),
    scale: u32,
}

impl Headless {
    /// Must be called before the first component is created.
    pub fn install(width: u32, height: u32, scale: u32) -> Result<Self> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(HeadlessPlatform { window: window.clone(), start: Instant::now() }))
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale as f32 });
        window.set_size(PhysicalSize::new(width * scale, height * scale));
        Ok(Self { window, size: (width * scale, height * scale), scale })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = (width * self.scale, height * self.scale);
        self.window.set_size(PhysicalSize::new(self.size.0, self.size.1));
    }

    pub fn update(&self) {
        slint::platform::update_timers_and_animations();
    }

    pub fn tap(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        self.window.dispatch_event(WindowEvent::PointerPressed { position, button });
        self.window.dispatch_event(WindowEvent::PointerReleased { position, button });
        self.window.dispatch_event(WindowEvent::PointerExited);
    }

    pub fn press(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        self.window.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    }

    pub fn move_to(&self, x: f32, y: f32) {
        self.window.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x, y) });
    }

    pub fn release(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        self.window.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
        self.window.dispatch_event(WindowEvent::PointerExited);
    }

    /// Turns the wheel of a mouse.
    pub fn scroll(&self, x: f32, y: f32, delta_y: f32) {
        self.window.dispatch_event(WindowEvent::PointerScrolled { position: LogicalPosition::new(x, y), delta_x: 0.0, delta_y });
    }

    pub fn key(&self, text: &str) {
        self.window.dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        self.window.dispatch_event(WindowEvent::KeyReleased { text: text.into() });
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.update();
        self.window.request_redraw();
        let (width, height) = self.size;
        let mut pixels = vec![PremultipliedRgbaColor::default(); (width * height) as usize];
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width as usize);
        });
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| [p.red, p.green, p.blue]).collect();
        let file = std::fs::File::create(path).with_context(|| format!("cannot write {}", path.display()))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&bytes)?;
        Ok(())
    }

    pub fn scale(&self) -> u32 {
        self.scale
    }
}
