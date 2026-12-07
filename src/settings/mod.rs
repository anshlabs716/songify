//! Application settings, stored under the XDG config directory.
//!
//! Songify does **not** ship a Spotify client id: users register their own app
//! in the Spotify Developer Dashboard (Development Mode allows a 5-user
//! allowlist). The id is therefore user configuration, not a build constant.
//!
//! Layout: `$XDG_CONFIG_HOME/songify/settings.json`

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::SongifyError;

/// Settings file name inside the config directory.
pub const SETTINGS_FILE: &str = "settings.json";

/// Where OAuth tokens are persisted (separate file, restrictive permissions).
pub const TOKEN_FILE: &str = "token.json";

/// Default loopback port for the OAuth redirect.
///
/// Spotify requires an exact redirect-uri match, so this must match the value
/// registered in the Developer Dashboard. It is configurable for that reason.
pub const DEFAULT_REDIRECT_PORT: u16 = 8989;

/// Persisted application settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// The user's Spotify application client id. Empty until configured.
    #[serde(default)]
    pub client_id: String,

    /// Loopback port used for the OAuth redirect.
    #[serde(default = "default_redirect_port")]
    pub redirect_port: u16,

    /// Whether the user has completed first-run setup.
    #[serde(default)]
    pub setup_complete: bool,

    /// Volume of the last selected device, remembered between sessions.
    #[serde(default)]
    pub last_device_id: Option<String>,

    /// Whether desktop notifications for track changes are enabled.
    #[serde(default = "default_true")]
    pub notifications_enabled: bool,

    /// Whether MPRIS (media-key / desktop integration) is enabled.
    #[serde(default = "default_true")]
    pub mpris_enabled: bool,
}

fn default_redirect_port() -> u16 {
    DEFAULT_REDIRECT_PORT
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            redirect_port: DEFAULT_REDIRECT_PORT,
            setup_complete: false,
            last_device_id: None,
            notifications_enabled: true,
            mpris_enabled: true,
        }
    }
}

impl Settings {
    /// The exact redirect URI registered with Spotify for this app.
    pub fn redirect_uri(&self) -> String {
        redirect_uri_for_port(self.redirect_port)
    }

    /// Whether a client id has been supplied and setup was completed.
    pub fn is_ready(&self) -> bool {
        self.setup_complete && !self.client_id.trim().is_empty()
    }

    /// Validate before persisting; returns a human-readable problem.
    pub fn validate(&self) -> Result<(), String> {
        let id = self.client_id.trim();
        if id.is_empty() {
            return Err("Spotify Client ID is required".into());
        }
        // Spotify client ids are 32-character hex strings.
        if id.len() != 32 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(
                "Client ID should be the 32-character value from the Spotify Developer Dashboard"
                    .into(),
            );
        }
        if self.redirect_port == 0 {
            return Err("Redirect port must be between 1 and 65535".into());
        }
        Ok(())
    }
}

/// Build the redirect URI for an arbitrary loopback port.
pub fn redirect_uri_for_port(port: u16) -> String {
    format!("http://127.0.0.1:{port}/callback")
}

/// Resolve the Songify config directory, honouring `XDG_CONFIG_HOME`.
pub fn config_dir() -> Result<PathBuf, SongifyError> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(dirs::config_dir)
        .ok_or_else(|| SongifyError::Config("could not resolve the config directory".into()))?;
    Ok(base.join("songify"))
}

/// Resolve the Songify cache directory (artwork, responses).
pub fn cache_dir() -> Result<PathBuf, SongifyError> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(dirs::cache_dir)
        .ok_or_else(|| SongifyError::Config("could not resolve the cache directory".into()))?;
    Ok(base.join("songify"))
}

/// Load settings, returning defaults when the file is absent or unreadable.
///
/// A corrupt file must not prevent the app from starting: we fall back to
/// defaults and let the user re-enter their client id.
pub fn load() -> Settings {
    match config_dir().map(|d| d.join(SETTINGS_FILE)) {
        Ok(path) if path.exists() => read_settings(&path).unwrap_or_default(),
        _ => Settings::default(),
    }
}

fn read_settings(path: &Path) -> Result<Settings, SongifyError> {
    let text = std::fs::read_to_string(path)?;
    let settings: Settings = serde_json::from_str(&text)?;
    Ok(settings)
}

/// Persist settings, creating the config directory if needed.
pub fn save(settings: &Settings) -> Result<(), SongifyError> {
    settings.validate().map_err(SongifyError::Config)?;
    let dir = config_dir()?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(SETTINGS_FILE);
    write_private(&path, &serde_json::to_string_pretty(settings)?)?;
    Ok(())
}

/// Write a file with `0600` permissions so tokens are not world-readable.
///
/// On non-Unix platforms this degrades to a plain write.
pub fn write_private(path: &Path, contents: &str) -> Result<(), SongifyError> {
    use std::io::Write;

    let mut file = std::fs::File::create(path)?;
    file.write_all(contents.as_bytes())?;
    file.sync_all()?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = file.metadata()?.permissions();
        perms.set_mode(0o600);
        std::fs::set_permissions(path, perms)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_are_not_ready() {
        let s = Settings::default();
        assert!(!s.is_ready());
        assert_eq!(s.client_id, "");
        assert_eq!(s.redirect_port, DEFAULT_REDIRECT_PORT);
        assert!(s.notifications_enabled);
        assert!(s.mpris_enabled);
    }

    #[test]
    fn redirect_uri_uses_loopback_and_port() {
        assert_eq!(
            redirect_uri_for_port(8989),
            "http://127.0.0.1:8989/callback"
        );
        let s = Settings {
            redirect_port: 1234,
            ..Settings::default()
        };
        assert_eq!(s.redirect_uri(), "http://127.0.0.1:1234/callback");
    }

    #[test]
    fn validate_requires_client_id() {
        let s = Settings::default();
        assert!(s.validate().is_err());
    }

    #[test]
    fn validate_accepts_32_char_hex_id() {
        let s = Settings {
            client_id: "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6".into(),
            setup_complete: true,
            ..Settings::default()
        };
        assert!(s.validate().is_ok());
        assert!(s.is_ready());
    }

    #[test]
    fn validate_rejects_malformed_client_id() {
        for bad in [
            "",
            "short",
            "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
            "with spaces here!!",
        ] {
            let s = Settings {
                client_id: bad.into(),
                ..Settings::default()
            };
            assert!(s.validate().is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn validate_rejects_zero_port() {
        let s = Settings {
            client_id: "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6".into(),
            redirect_port: 0,
            ..Settings::default()
        };
        assert!(s.validate().is_err());
    }

    #[test]
    fn round_trips_through_json() {
        let s = Settings {
            client_id: "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6".into(),
            redirect_port: 9000,
            setup_complete: true,
            last_device_id: Some("dev1".into()),
            notifications_enabled: false,
            mpris_enabled: false,
        };
        let text = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn deserializes_from_empty_object_using_defaults() {
        let s: Settings = serde_json::from_str("{}").expect("empty config must parse");
        assert_eq!(s, Settings::default());
        assert_eq!(s.redirect_port, DEFAULT_REDIRECT_PORT);
    }

    #[test]
    fn missing_fields_in_partial_config_are_defaulted() {
        let s: Settings = serde_json::from_str(r#"{"client_id":"abc"}"#).unwrap();
        assert_eq!(s.client_id, "abc");
        assert_eq!(s.redirect_port, DEFAULT_REDIRECT_PORT);
        assert!(s.notifications_enabled);
    }

    #[test]
    fn config_dir_follows_xdg_config_home() {
        // Isolate from the real home directory.
        std::env::set_var("XDG_CONFIG_HOME", "/tmp/opencode/xdg-config-test");
        let dir = config_dir().expect("config dir");
        assert_eq!(dir, PathBuf::from("/tmp/opencode/xdg-config-test/songify"));
        std::env::remove_var("XDG_CONFIG_HOME");
    }

    #[test]
    fn settings_file_name_is_stable() {
        assert_eq!(SETTINGS_FILE, "settings.json");
        assert_eq!(TOKEN_FILE, "token.json");
    }
}
