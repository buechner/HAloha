//! Connects the window with Home Assistant or the demo, whichever system it runs on.

use crate::MainWindow;
use crate::app::{self, Shared};
use crate::client::{self, Command, Event, Options};
use crate::config::{Config, Display};
use crate::demo::Demo;
use anyhow::Result;
use slint::Timer;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

/// Starts with Home Assistant, or with the demo if there is no configuration. Without an
/// event loop, the caller has to look for events by itself.
pub fn start(window: &MainWindow, display: &Display, config: Option<&Config>, has_event_loop: bool) -> Result<(Shared, mpsc::Receiver<Event>)> {
    // Events wait here until the UI thread takes them all in one step.
    let (event_tx, event_rx) = mpsc::channel::<Event>();
    let app = match config {
        Some(config) => {
            let options = Options {
                token: config.token()?,
                url: config.home_assistant.url.clone(),
                language: display.language.clone(),
                dashboard: display.dashboard.clone(),
            };
            let (command_tx, command_rx) = unbounded_channel();
            let app = app::start(window, display, move |command| {
                let _ = command_tx.send(command);
            });
            spawn_client(options, event_tx, command_rx, has_event_loop)?;
            app
        }
        None => {
            let (demo, events) = Demo::start();
            for event in events {
                event_tx.send(event)?;
            }
            app::start(window, display, move |command: Command| {
                for event in demo.answer(&command) {
                    let _ = event_tx.send(event);
                }
                wake();
            })
        }
    };
    Ok((app, event_rx))
}

/// Shows events as they come, from now on. The result has to be kept: it moves the clocks.
#[must_use]
pub fn follow(app: Shared, events: mpsc::Receiver<Event>) -> Timer {
    let clock = app::start_clock(&app);
    WAKER.set(Some(Rc::new(move || drain(&app, &events))));
    wake();
    clock
}

/// Calls this each time the token is refused.
pub fn on_refused(then: impl Fn() + 'static) {
    REFUSED.set(Some(Rc::new(then)));
}

fn spawn_client(options: Options, events: mpsc::Sender<Event>, commands: UnboundedReceiver<Command>, has_event_loop: bool) -> Result<()> {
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

type Hook = RefCell<Option<Rc<dyn Fn()>>>;

thread_local! {
    static WAKER: Hook = const { RefCell::new(None) };
    static REFUSED: Hook = const { RefCell::new(None) };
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
    let (mut changed, mut refused) = (false, false);
    {
        let mut app = app.borrow_mut();
        while let Ok(event) = events.try_recv() {
            if let Some(event) = app.show_frame(event) {
                refused |= matches!(event, Event::AuthFailed(_));
                app.handle(event);
                changed = true;
            }
        }
        if changed {
            app.refresh();
        }
    }
    if refused && let Some(then) = REFUSED.with_borrow(Clone::clone) {
        then();
    }
}
