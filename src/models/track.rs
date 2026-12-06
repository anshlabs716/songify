//! Track model.
//!
//! **Removed fields (Feb 2026):** `popularity`, `available_markets`,
//! `linked_from`. `preview_url` is deprecated. All are `Option` with
//! `#[serde(default)]` so responses that omit them still deserialize, and the
//! UI renders "—" rather than inventing a value.

use serde::{Deserialize, Serialize};

use super::images::Image;
use super::{SpotifyId, SpotifyUri};

/// A Spotify track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: SpotifyId,
    pub name: String,
    pub uri: SpotifyUri,

    #[serde(default)]
    pub artists: Vec<super::artist::SimplifiedArtist>,

    #[serde(default)]
    pub album: Option<super::album::SimplifiedAlbum>,

    /// Milliseconds. Absent on some simplified payloads.
    #[serde(default)]
    pub duration_ms: Option<u64>,

    #[serde(default)]
    pub explicit: bool,

    /// **Removed** in Feb 2026 — present only in older cached payloads.
    /// Kept as `Option` so legacy cache entries still load.
    #[serde(default)]
    pub popularity: Option<u8>,

    /// **Removed** in Feb 2026.
    #[serde(default)]
    pub available_markets: Option<Vec<String>>,

    /// **Deprecated** — track relinking.
    #[serde(default)]
    pub linked_from: Option<serde_json::Value>,

    /// **Deprecated** — 30s preview clip; often `null`.
    #[serde(default)]
    pub preview_url: Option<String>,

    /// `true` for local files. Local files **cannot** be added to playlists.
    #[serde(default)]
    pub is_local: bool,

    #[serde(default)]
    pub disc_number: Option<u32>,

    #[serde(default)]
    pub track_number: Option<u32>,

    /// Content restriction, when applied.
    #[serde(default)]
    pub restrictions: Option<Restriction>,
}

/// A content restriction applied to a playable item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restriction {
    /// Spotify may add new values, so this stays a `String`.
    pub reason: String,
}

impl Track {
    /// Best available artwork for this track, if any.
    pub fn artwork(&self) -> Option<&Image> {
        self.album.as_ref().and_then(|a| a.images.first())
    }

    /// Rendered artist line, e.g. `"Artist A, Artist B"`.
    pub fn artist_line(&self) -> String {
        self.artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Whether this track may be inserted into a playlist.
    pub fn is_playlistable(&self) -> bool {
        !self.is_local && super::MediaType::uri_is_playlistable(&self.uri)
    }

    /// `m:ss` duration, or `None` when the API did not supply one.
    pub fn duration_display(&self) -> Option<String> {
        self.duration_ms.map(format_millis)
    }
}

/// Format milliseconds as `m:ss` (or `h:mm:ss` for long items).
pub fn format_millis(ms: u64) -> String {
    let total_secs = ms / 1000;
    let secs = total_secs % 60;
    let mins = (total_secs / 60) % 60;
    let hours = total_secs / 3600;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A track as returned *after* the February 2026 field removals.
    const MODERN_TRACK: &str = r#"{
        "id": "4cOdK2wGLETKBW3PvgPWqT",
        "name": "Never Gonna Give You Up",
        "uri": "spotify:track:4cOdK2wGLETKBW3PvgPWqT",
        "artists": [{"id":"1","name":"Rick Astley","uri":"spotify:artist:1","type":"artist"}],
        "album": {"id":"a","name":"Whenever You Need Somebody","album_type":"album","uri":"spotify:album:a","images":[]},
        "duration_ms": 213000,
        "explicit": false,
        "is_local": false
    }"#;

    #[test]
    fn deserializes_response_without_removed_fields() {
        let t: Track = serde_json::from_str(MODERN_TRACK).expect("modern track must parse");
        assert_eq!(t.name, "Never Gonna Give You Up");
        // Removed fields must default to None rather than erroring.
        assert_eq!(t.popularity, None);
        assert_eq!(t.available_markets, None);
        assert_eq!(t.linked_from, None);
        assert_eq!(t.preview_url, None);
    }

    #[test]
    fn deserializes_legacy_response_that_still_has_popularity() {
        let legacy = MODERN_TRACK.replace(
            "\"duration_ms\": 213000",
            "\"duration_ms\": 213000, \"popularity\": 88, \"available_markets\":[\"US\",\"GB\"]",
        );
        let t: Track = serde_json::from_str(&legacy).expect("legacy track must parse");
        assert_eq!(t.popularity, Some(88));
        assert_eq!(t.available_markets.as_ref().map(|m| m.len()), Some(2));
    }

    #[test]
    fn artist_line_joins_multiple_artists() {
        let t: Track = serde_json::from_str(MODERN_TRACK).unwrap();
        assert_eq!(t.artist_line(), "Rick Astley");
    }

    #[test]
    fn local_file_is_not_playlistable() {
        let mut t: Track = serde_json::from_str(MODERN_TRACK).unwrap();
        assert!(t.is_playlistable());
        t.is_local = true;
        assert!(!t.is_playlistable());
    }

    #[test]
    fn duration_formats_as_minutes_seconds() {
        assert_eq!(format_millis(213_000), "3:33");
        assert_eq!(format_millis(65_000), "1:05");
        assert_eq!(format_millis(0), "0:00");
        assert_eq!(format_millis(3_723_000), "1:02:03");
    }

    #[test]
    fn duration_display_is_none_when_missing() {
        let mut t: Track = serde_json::from_str(MODERN_TRACK).unwrap();
        assert_eq!(t.duration_display(), Some("3:33".into()));
        t.duration_ms = None;
        assert_eq!(t.duration_display(), None);
    }

    #[test]
    fn unknown_restriction_reason_does_not_break_parsing() {
        let json = MODERN_TRACK.replace(
            "\"is_local\": false",
            "\"is_local\": false, \"restrictions\": {\"reason\": \"something_new\"}",
        );
        let t: Track = serde_json::from_str(&json).unwrap();
        assert_eq!(
            t.restrictions.map(|r| r.reason),
            Some("something_new".into())
        );
    }
}
