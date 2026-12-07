//! Playback state models: `GET /me/player` and `GET /me/player/currently-playing`.

use serde::{Deserialize, Serialize};

use super::queue::QueueItem;

/// Spotify's repeat mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RepeatState {
    #[default]
    Off,
    Context,
    Track,
}

impl RepeatState {
    /// The value sent back to `PUT /me/player/repeat?state=`.
    pub fn api_value(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Context => "context",
            Self::Track => "track",
        }
    }

    /// Advance `off → context → track → off`, matching the Spotify client.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Context,
            Self::Context => Self::Track,
            Self::Track => Self::Off,
        }
    }

    /// Icon for the repeat button.
    pub fn icon_name(self) -> &'static str {
        match self {
            Self::Off => "media-playlist-repeat-symbolic",
            Self::Context => "media-playlist-repeat-symbolic",
            Self::Track => "media-playlist-repeat-song-symbolic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Repeat off",
            Self::Context => "Repeat all",
            Self::Track => "Repeat one",
        }
    }
}

/// Where playback would resume from (album/artist/playlist).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackContext {
    #[serde(rename = "type", default)]
    pub context_type: Option<String>,

    #[serde(default)]
    pub uri: Option<String>,
}

/// Full playback state from `GET /me/player`.
///
/// Spotify returns **204 No Content** when nothing is playing, so callers must
/// treat an empty body as "no active playback" rather than a parse error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybackState {
    #[serde(default)]
    pub device: super::device::Device,

    #[serde(default)]
    pub is_playing: bool,

    #[serde(default)]
    pub item: Option<QueueItem>,

    /// Milliseconds into the current item. `null` when nothing plays.
    #[serde(default)]
    pub progress_ms: Option<u64>,

    #[serde(default)]
    pub repeat_state: RepeatState,

    #[serde(default)]
    pub shuffle_state: bool,

    #[serde(default)]
    pub context: Option<PlaybackContext>,

    /// Unix millis of the last state change; used to detect external changes.
    #[serde(default)]
    pub timestamp: Option<u64>,

    #[serde(default)]
    pub currently_playing_type: Option<String>,
}

/// Reduced payload from `GET /me/player/currently-playing`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurrentlyPlaying {
    #[serde(default)]
    pub is_playing: bool,

    #[serde(default)]
    pub item: Option<QueueItem>,

    #[serde(default)]
    pub progress_ms: Option<u64>,

    #[serde(default)]
    pub context: Option<PlaybackContext>,

    #[serde(default)]
    pub timestamp: Option<u64>,
}

impl PlaybackState {
    /// Position in seconds, clamped to the item's duration.
    ///
    /// Spotify can report a progress slightly past the end during track
    /// transitions; clamping keeps the seek slider from overshooting.
    pub fn progress_secs(&self) -> u64 {
        let ms = self.progress_ms.unwrap_or(0);
        let dur = self
            .item
            .as_ref()
            .and_then(|i| i.duration_ms())
            .unwrap_or(0);
        let ms = if dur > 0 { ms.min(dur) } else { ms };
        ms / 1000
    }

    /// Total duration in seconds, when known.
    pub fn duration_secs(&self) -> Option<u64> {
        self.item
            .as_ref()
            .and_then(|i| i.duration_ms())
            .map(|ms| ms / 1000)
    }

    /// Progress fraction in `0.0..=1.0`, or `None` when duration is unknown.
    ///
    /// Returns `None` rather than `0.0` so the UI can render an indeterminate
    /// bar instead of a misleading "at the start" position.
    pub fn progress_fraction(&self) -> Option<f64> {
        let dur = self.item.as_ref()?.duration_ms()?;
        if dur == 0 {
            return None;
        }
        Some((self.progress_ms.unwrap_or(0) as f64 / dur as f64).clamp(0.0, 1.0))
    }
}

impl CurrentlyPlaying {
    pub fn progress_fraction(&self) -> Option<f64> {
        let dur = self.item.as_ref()?.duration_ms()?;
        if dur == 0 {
            return None;
        }
        Some((self.progress_ms.unwrap_or(0) as f64 / dur as f64).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_state_round_trips_api_values() {
        assert_eq!(RepeatState::Off.api_value(), "off");
        assert_eq!(RepeatState::Context.api_value(), "context");
        assert_eq!(RepeatState::Track.api_value(), "track");
        assert_eq!(
            serde_json::from_str::<RepeatState>(r#""context""#).unwrap(),
            RepeatState::Context
        );
        assert_eq!(
            serde_json::from_str::<RepeatState>(r#""off""#).unwrap(),
            RepeatState::Off
        );
    }

    #[test]
    fn repeat_state_cycles_off_context_track() {
        assert_eq!(RepeatState::Off.next(), RepeatState::Context);
        assert_eq!(RepeatState::Context.next(), RepeatState::Track);
        assert_eq!(RepeatState::Track.next(), RepeatState::Off);
    }

    #[test]
    fn repeat_state_defaults_to_off_when_absent() {
        #[derive(serde::Deserialize)]
        struct R {
            #[serde(default)]
            repeat_state: RepeatState,
        }
        let r: R = serde_json::from_str("{}").unwrap();
        assert_eq!(r.repeat_state, RepeatState::Off);
    }

    const PLAYING: &str = r#"{
        "device": {"id":"d","name":"PC","type":"Computer","volume_percent":60,"is_active":true},
        "is_playing": true,
        "item": {"id":"t","name":"Song","uri":"spotify:track:t","type":"track",
                 "artists":[{"id":"a","name":"Artist","uri":"spotify:artist:a"}],
                 "duration_ms": 200000, "is_local": false},
        "progress_ms": 50000,
        "repeat_state": "context",
        "shuffle_state": true,
        "context": {"type":"album","uri":"spotify:album:x"},
        "timestamp": 1700000000000
    }"#;

    #[test]
    fn parses_full_playback_state() {
        let p: PlaybackState = serde_json::from_str(PLAYING).expect("state must parse");
        assert!(p.is_playing);
        assert!(p.shuffle_state);
        assert_eq!(p.repeat_state, RepeatState::Context);
        assert_eq!(p.progress_secs(), 50);
        assert_eq!(p.duration_secs(), Some(200));
        assert_eq!(p.progress_fraction(), Some(0.25));
        assert_eq!(p.device.name, "PC");
        assert_eq!(
            p.context.as_ref().unwrap().context_type.as_deref(),
            Some("album")
        );
    }

    #[test]
    fn progress_is_clamped_to_duration() {
        // Spotify sometimes reports progress past the end during transitions.
        let json = PLAYING.replace("\"progress_ms\": 50000", "\"progress_ms\": 250000");
        let p: PlaybackState = serde_json::from_str(&json).unwrap();
        assert_eq!(p.progress_secs(), 200);
        assert_eq!(p.progress_fraction(), Some(1.0));
    }

    #[test]
    fn fraction_is_none_when_duration_unknown() {
        // No item at all (e.g. an ad or a local stream without metadata).
        let json = r#"{"is_playing":true,"progress_ms":1000}"#;
        let p: PlaybackState = serde_json::from_str(json).unwrap();
        assert_eq!(p.progress_fraction(), None);
        assert_eq!(p.duration_secs(), None);
        assert_eq!(p.progress_secs(), 1);
    }

    #[test]
    fn zero_duration_yields_none_not_divide_by_zero() {
        let json = PLAYING.replace("\"duration_ms\": 200000", "\"duration_ms\": 0");
        let p: PlaybackState = serde_json::from_str(&json).unwrap();
        assert_eq!(p.progress_fraction(), None);
    }

    #[test]
    fn parses_204_style_empty_body_as_no_playback() {
        // The API returns 204 with an empty body; the client maps that to an
        // empty JSON object, which must parse into a "nothing playing" state.
        let p: PlaybackState = serde_json::from_str("{}").expect("empty body must parse");
        assert!(!p.is_playing);
        assert_eq!(p.item, None);
        assert_eq!(p.progress_ms, None);
        assert!(!p.device.is_active);
    }

    #[test]
    fn currently_playing_parses_and_computes_fraction() {
        let json = r#"{
            "is_playing": true,
            "item": {"id":"t","name":"S","uri":"spotify:track:t","type":"track",
                     "artists":[],"duration_ms":100000,"is_local":false},
            "progress_ms": 25000
        }"#;
        let c: CurrentlyPlaying = serde_json::from_str(json).unwrap();
        assert_eq!(c.progress_fraction(), Some(0.25));
    }

    #[test]
    fn shuffle_and_repeat_are_absent_safe() {
        let p: PlaybackState = serde_json::from_str(r#"{"is_playing":false}"#).unwrap();
        assert!(!p.shuffle_state);
        assert_eq!(p.repeat_state, RepeatState::Off);
    }
}
