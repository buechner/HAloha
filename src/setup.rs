//! Asks for the address and the token on the screen, for devices without a file for them.

use crate::config::{Config, Display, Theme, websocket_url};
use crate::{MainWindow, SetupForm, SetupWords, run};
use anyhow::{Context, Result};
use slint::{ComponentHandle, Timer};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use toml::{Table, Value};

const CONFIG: &str = "config.toml";
const TOKEN: &str = "ha_token";

/// Whether the system starts the program by itself, and how to change that.
pub struct Autostart {
    pub on: Box<dyn Fn() -> bool>,
    pub set: Box<dyn Fn(bool)>,
}

/// What runs in the window, and where its settings are.
struct Setup {
    window: slint::Weak<MainWindow>,
    folder: PathBuf,
    language: String,
    clock: Option<Timer>,
    autostart: Option<Autostart>,
}

/// Starts with the settings in this folder. If there are none, it asks for them.
pub fn start(window: &MainWindow, folder: PathBuf, language: &str, autostart: Option<Autostart>) {
    let setup = Rc::new(RefCell::new(Setup { window: window.as_weak(), folder, language: language.into(), clock: None, autostart }));
    window.set_setup_words(words(language));
    // While it is open, an old token can be refused again.
    let shared = setup.clone();
    run::on_refused(move || {
        let refused = words(&shared.borrow().language).refused;
        shared.borrow().ask(&refused);
    });
    let shared = setup.clone();
    window.on_setup_open(move || shared.borrow().ask(""));
    let shared = setup.clone();
    window.on_setup_connect(move |address, token, light| {
        let mut setup = shared.borrow_mut();
        let result = save(&setup.folder, &setup.language, &address, &token, light).and_then(|()| setup.connect());
        if let Err(problem) = result {
            setup.ask(&format!("{problem:#}"));
        }
    });
    let shared = setup.clone();
    let weak = window.as_weak();
    window.on_setup_autostart(move |on| {
        let setup = shared.borrow();
        if let (Some(autostart), Some(window)) = (&setup.autostart, weak.upgrade()) {
            (autostart.set)(on);
            // What was typed stays.
            let mut form = window.get_setup();
            form.starts = (autostart.on)();
            window.set_setup(form);
        }
    });
    let shared = setup.clone();
    window.on_setup_demo(move || {
        let mut setup = shared.borrow_mut();
        let display = Display { language: setup.language.clone(), ..Default::default() };
        if let Err(problem) = setup.show(&display, None) {
            setup.ask(&format!("{problem:#}"));
        }
    });
    let mut setup = setup.borrow_mut();
    if !setup.folder.join(CONFIG).exists() {
        setup.ask("");
    } else if let Err(problem) = setup.connect() {
        setup.ask(&format!("{problem:#}"));
    }
}

impl Setup {
    fn ask(&self, problem: &str) {
        let Some(window) = self.window.upgrade() else { return };
        let known = Config::load(&self.folder.join(CONFIG)).ok();
        // A text that was typed stays.
        let typed = window.get_setup();
        window.set_setup(SetupForm {
            open: true,
            address: known.as_ref().map(|c| c.home_assistant.url.as_str().into()).unwrap_or(typed.address),
            has_token: known.as_ref().is_some_and(|c| c.token().is_ok()),
            light: known.as_ref().map_or(typed.light, |c| c.display.theme == Theme::Light),
            running: self.clock.is_some(),
            can_start: self.autostart.is_some(),
            starts: self.autostart.as_ref().is_some_and(|a| (a.on)()),
            problem: problem.into(),
        });
    }

    fn connect(&mut self) -> Result<()> {
        let config = Config::load(&self.folder.join(CONFIG))?;
        self.show(&config.display, Some(&config))
    }

    fn show(&mut self, display: &Display, config: Option<&Config>) -> Result<()> {
        let window = self.window.upgrade().context("the window is closed")?;
        // This ends the connection from before.
        let (app, events) = run::start(&window, display, config, true)?;
        self.clock = Some(run::follow(app, events));
        window.set_setup(SetupForm::default());
        Ok(())
    }
}

/// Completes what people type, such as `192.168.1.5`.
fn address(text: &str) -> String {
    let text = text.trim();
    let whole = text.contains("://");
    let text = text.trim_end_matches('/');
    if whole {
        return text.into();
    }
    let host = text.split('/').next().unwrap_or_default();
    // The colons of an IPv6 address are in brackets.
    let port = host.rsplit(']').next().is_some_and(|end| end.contains(':'));
    if port || text.contains('/') { format!("http://{text}") } else { format!("http://{text}:8123") }
}

/// Keeps other settings that are in the file. Without a new token, the old one stays.
fn save(folder: &Path, language: &str, address_text: &str, token: &str, light: bool) -> Result<()> {
    let words = words(language);
    let url = address(address_text);
    let host = url.split("://").nth(1).unwrap_or_default();
    if websocket_url(&url).is_err() || host.is_empty() || host.starts_with(':') || url.contains(char::is_whitespace) {
        anyhow::bail!("{}", words.wrong_address);
    }
    let token: String = token.split_whitespace().collect();
    if token.is_empty() && !folder.join(TOKEN).exists() {
        anyhow::bail!("{}", words.no_token);
    }
    std::fs::create_dir_all(folder)?;
    let file = folder.join(CONFIG);
    let mut settings: Table = std::fs::read_to_string(&file).ok().and_then(|text| text.parse().ok()).unwrap_or_default();
    let mut set = |part: &str, name: &str, value: &str, replace: bool| {
        let part = settings.entry(part).or_insert_with(|| Value::Table(Table::new()));
        if let Some(part) = part.as_table_mut()
            && (replace || !part.contains_key(name))
        {
            part.insert(name.into(), value.into());
        }
    };
    set("home_assistant", "url", &url, true);
    set("home_assistant", "token_file", TOKEN, true);
    set("display", "theme", if light { "light" } else { "dark" }, true);
    set("display", "language", language, false);
    if !token.is_empty() {
        write(&folder.join(TOKEN), &token)?;
    }
    write(&file, &settings.to_string())
}

/// Only for this user, and never half of it.
fn write(file: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let new = file.with_extension("new");
    let _ = std::fs::remove_file(&new);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut open = options.open(&new).with_context(|| format!("cannot write {}", new.display()))?;
    open.write_all(text.as_bytes())?;
    open.sync_all()?;
    std::fs::rename(&new, file)?;
    Ok(())
}

fn words(language: &str) -> SetupWords {
    let german = language.split(['-', '_']).next() == Some("de");
    let text = |english: &str, other: &str| if german { other.into() } else { english.into() };
    SetupWords {
        about: text("Connect HAloha to your Home Assistant.", "Verbinde HAloha mit deinem Home Assistant."),
        address: text("Address, such as homeassistant.local:8123", "Adresse, z. B. homeassistant.local:8123"),
        token: text("Long-lived access token", "Langlebiges Zugriffstoken"),
        kept: text("New token (empty: keep the old one)", "Neues Token (leer: altes behalten)"),
        hint: text(
            "Create the token in Home Assistant: your profile > Security. For a wall tablet, use a user without administrator rights.",
            "Das Token erstellst du in Home Assistant: dein Profil > Sicherheit. Nimm für ein Wandtablet einen Benutzer ohne Administratorrechte.",
        ),
        paste: text("Paste", "Einfügen"),
        light: text("Light theme", "Helles Design"),
        start: text("Start with the device", "Mit dem Gerät starten"),
        start_hint: text(
            "HAloha becomes the home screen. Choose it on the page that opens. The back button leads here again.",
            "HAloha wird der Startbildschirm. Wähle es auf der Seite, die sich öffnet. Die Zurück-Taste führt wieder hierher.",
        ),
        connect: text("Connect", "Verbinden"),
        demo: text("Show the demo", "Demo ansehen"),
        cancel: text("Cancel", "Abbrechen"),
        refused: text("Home Assistant refused the token.", "Home Assistant hat das Token abgelehnt."),
        wrong_address: text("This is not an address.", "Das ist keine Adresse."),
        no_token: text("The token is missing.", "Das Token fehlt."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_addresses() {
        for (typed, full) in [
            (" 192.168.1.5 ", "http://192.168.1.5:8123"),
            ("homeassistant.local:80/", "http://homeassistant.local:80"),
            ("https://home.example/", "https://home.example"),
            ("home.example/ha", "http://home.example/ha"),
            ("[fe80::1]", "http://[fe80::1]:8123"),
            ("[fe80::1]:80", "http://[fe80::1]:80"),
        ] {
            assert_eq!(address(typed), full);
        }
    }

    #[test]
    fn saves_settings_and_keeps_the_others() {
        let folder = std::env::temp_dir().join(format!("haloha-setup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for wrong in ["", "ftp://home", "http://", "my home", ":8123"] {
            assert!(save(&folder, "en", wrong, "abc", false).is_err(), "{wrong}");
        }
        assert_eq!(save(&folder, "de", "home", " ", false).unwrap_err().to_string(), "Das Token fehlt.");
        assert!(!folder.exists());

        save(&folder, "de", "home", " abc\ndef ", false).unwrap();
        let file = folder.join(CONFIG);
        let config = Config::load(&file).unwrap();
        assert_eq!((config.home_assistant.url.as_str(), config.display.language.as_str()), ("http://home:8123", "de"));
        assert_eq!(std::fs::read_to_string(folder.join(TOKEN)).unwrap(), "abcdef");
        #[cfg(unix)]
        for name in [CONFIG, TOKEN] {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(folder.join(name)).unwrap().permissions().mode() & 0o777, 0o600);
        }

        let more = std::fs::read_to_string(&file).unwrap().replace("[display]", "[display]\ndashboard = \"wall\"");
        std::fs::write(&file, more).unwrap();
        save(&folder, "en", "https://other", "", true).unwrap();
        let config = Config::load(&file).unwrap();
        assert_eq!((config.home_assistant.url.as_str(), config.display.dashboard.as_deref()), ("https://other", Some("wall")));
        assert_eq!((config.display.language.as_str(), config.display.theme), ("de", Theme::Light));
        assert_eq!(std::fs::read_to_string(folder.join(TOKEN)).unwrap(), "abcdef");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
