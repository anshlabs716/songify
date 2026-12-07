//! Playback device (Spotify Connect) model.

use serde::{Deserialize, Serialize};

/// A device Spotify can play on, from `GET /me/player/devices`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Device {
    #[serde(default)]
    pub id: Option<String>,

    pub name: String,

    /// `Computer`, `Smartphone`, `Speaker`, `TV`, `AVR`, `STB`, `AudioDongle`,
    /// `GameConsole`, `CastVideo`, `CastAudio`, `Automobile`, `Unknown`.
    #[serde(rename = "type", default)]
    pub device_type: Option<String>,

    #[serde(default)]
    pub volume_percent: Option<u8>,

    #[serde(default)]
    pub is_active: bool,

    #[serde(default)]
    pub is_private_session: bool,

    /// Restricted devices accept no volume/control commands.
    #[serde(default)]
    pub is_restricted: bool,
}

impl Device {
    /// A stable key for widget list rows; falls back to name when Spotify
    /// omits the id (some cast devices do).
    pub fn key(&self) -> &str {
        self.id.as_deref().unwrap_or(&self.name)
    }

    /// Icon name for the device type, defaulting to a generic speaker.
    pub fn icon_name(&self) -> &'static str {
        match self.device_type.as_deref() {
            Some("Computer") => "computer-symbolic",
            Some("Smartphone") => "phone-symbolic",
            Some("TV") | Some("CastVideo") => "tv-symbolic",
            Some("Automobile") => "automotive-symbolic",
            Some("Speaker") | Some("CastAudio") | Some("AudioDongle") => "audio-speakers-symbolic",
            Some("GameConsole") => "applications-games-symbolic",
            _ => "audio-speakers-symbolic",
        }
    }

    /// Whether this device can be transferred to and controlled.
    pub fn is_controllable(&self) -> bool {
        !self.is_restricted
    }

    pub fn volume_label(&self) -> String {
        match self.volume_percent {
            Some(v) => format!("{v}%"),
            None => "—".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_active_device() {
        let json = r#"{
            "id": "abc123",
            "name": "Kitchen Speaker",
            "type": "Speaker",
            "volume_percent": 45,
            "is_active": true,
            "is_private_session": false,
            "is_restricted": false
        }"#;
        let d: Device = serde_json::from_str(json).expect("device must parse");
        assert!(d.is_active);
        assert!(d.is_controllable());
        assert_eq!(d.volume_label(), "45%");
        assert_eq!(d.icon_name(), "audio-speakers-symbolic");
        assert_eq!(d.key(), "abc123");
    }

    #[test]
    fn parses_device_with_missing_optional_fields() {
        // Cast devices can omit id, type and volume entirely.
        let json = r#"{"name": "Living Room"}"#;
        let d: Device = serde_json::from_str(json).expect("minimal device must parse");
        assert!(!d.is_active);
        assert!(!d.is_restricted);
        assert_eq!(d.volume_percent, None);
        assert_eq!(d.volume_label(), "—");
        assert_eq!(d.key(), "Living Room");
        assert_eq!(d.device_type, None);
    }

    #[test]
    fn restricted_device_is_not_controllable() {
        let json = r#"{"name":"TV","is_restricted":true}"#;
        let d: Device = serde_json::from_str(json).unwrap();
        assert!(!d.is_controllable());
    }

    #[test]
    fn device_type_maps_to_icon() {
        let cases = [
            (r#"{"name":"p","type":"Computer"}"#, "computer-symbolic"),
            (r#"{"name":"p","type":"Smartphone"}"#, "phone-symbolic"),
            (r#"{"name":"p","type":"TV"}"#, "tv-symbolic"),
            (r#"{"name":"p","type":"Automobile"}"#, "automotive-symbolic"),
            (
                r#"{"name":"p","type":"CastAudio"}"#,
                "audio-speakers-symbolic",
            ),
            (
                r#"{"name":"p","type":"SomethingNew"}"#,
                "audio-speakers-symbolic",
            ),
        ];
        for (json, icon) in cases {
            let d: Device = serde_json::from_str(json).unwrap();
            assert_eq!(d.icon_name(), icon, "for {json}");
        }
    }

    #[test]
    fn devices_response_parses_with_empty_list() {
        let json = r#"{"devices":[]}"#;
        #[derive(serde::Deserialize)]
        struct R {
            devices: Vec<Device>,
        }
        let r: R = serde_json::from_str(json).unwrap();
        assert!(r.devices.is_empty());
    }
}
