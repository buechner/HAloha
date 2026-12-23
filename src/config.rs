use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub home_assistant: HomeAssistant,
    #[serde(default)]
    pub display: Display,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeAssistant {
    pub url: String,
    pub token_file: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Display {
    pub dashboard: Option<String>,
    pub view: Option<String>,
    pub theme: Theme,
    pub language: String,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub hide_header: bool,
    /// Whether a keyboard opens on the screen for text fields.
    pub keyboard: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            dashboard: None,
            view: None,
            theme: Theme::Dark,
            language: "en".into(),
            width: 1024,
            height: 600,
            fullscreen: false,
            hide_header: false,
            // Without a desktop, there is probably only a touchscreen.
            keyboard: cfg!(feature = "kiosk"),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let mut config: Self =
            toml::from_str(&text).with_context(|| format!("invalid {}", path.display()))?;
        // A relative token path is relative to the configuration file.
        if let (Some(file), Some(dir)) = (&config.home_assistant.token_file, path.parent()) {
            config.home_assistant.token_file = Some(dir.join(file));
        }
        Ok(config)
    }

    pub fn token(&self) -> Result<String> {
        if let Ok(token) = std::env::var("HASS_TOKEN") {
            return Ok(token.trim().to_string());
        }
        let Some(file) = &self.home_assistant.token_file else {
            bail!("set home_assistant.token_file or the HASS_TOKEN environment variable");
        };
        let token = std::fs::read_to_string(file)
            .with_context(|| format!("cannot read token file {}", file.display()))?;
        Ok(token.trim().to_string())
    }
}

/// `http://host:8123/prefix` becomes `ws://host:8123/prefix/api/websocket`.
pub fn websocket_url(base: &str) -> Result<String> {
    let base = base.trim_end_matches('/');
    if let Some(rest) = base.strip_prefix("https://") {
        Ok(format!("wss://{rest}/api/websocket"))
    } else if let Some(rest) = base.strip_prefix("http://") {
        Ok(format!("ws://{rest}/api/websocket"))
    } else {
        bail!("home_assistant.url must start with http:// or https://")
    }
}
