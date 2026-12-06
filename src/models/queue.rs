//! Queue models and capability declarations.
//!
//! # Two different "queues" (plan §3)
//!
//! | Thing | Reorder? | Clear? | Add? |
//! |---|---|---|---|
//! | **Playlist items** | ✅ `PUT /playlists/{id}/items` (`range_start`, `insert_before`, `snapshot_id`) | ✅ same endpoint with `uris` | ✅ |
//! | **Active playback queue** | ❌ no endpoint | ❌ no endpoint | ✅ append only |
//!
//! [`QueueCapability`] makes the distinction explicit so the UI renders the
//! right controls as *visibly disabled with a reason* instead of faking them.

use serde::{Deserialize, Serialize};

use super::track::Track;
use super::MediaType;

/// Whether a given operation is backed by a real Spotify endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueCapability {
    Supported,
    Unavailable { reason: &'static str },
}

/// Why the active playback queue cannot be reordered.
pub const QUEUE_REORDER_UNAVAILABLE: &str =
    "Spotify exposes no endpoint to reorder the active playback queue";

/// Why the active playback queue cannot be cleared.
pub const QUEUE_CLEAR_UNAVAILABLE: &str =
    "Spotify exposes no endpoint to clear the active playback queue";

impl QueueCapability {
    pub fn is_supported(&self) -> bool {
        matches!(self, Self::Supported)
    }

    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::Supported => None,
            Self::Unavailable { reason } => Some(reason),
        }
    }

    /// Reordering the *active playback queue* — never supported.
    pub fn playback_queue_reorder() -> Self {
        Self::Unavailable {
            reason: QUEUE_REORDER_UNAVAILABLE,
        }
    }

    /// Clearing the *active playback queue* — never supported.
    pub fn playback_queue_clear() -> Self {
        Self::Unavailable {
            reason: QUEUE_CLEAR_UNAVAILABLE,
        }
    }

    /// Reordering items *inside a playlist* — supported.
    pub fn playlist_item_reorder() -> Self {
        Self::Supported
    }

    /// Clearing/replacing items *inside a playlist* — supported.
    pub fn playlist_item_clear() -> Self {
        Self::Supported
    }
}

/// Response of `GET /me/player/queue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Queue {
    /// The currently playing item, if any.
    #[serde(default)]
    pub currently_playing: Option<QueueItem>,

    /// Upcoming items. Empty when nothing is queued.
    #[serde(default)]
    pub queue: Vec<QueueItem>,
}

/// A queue entry: a track **or** an episode.
///
/// Spotify returns a heterogeneous array; we keep the raw `uri` so that
/// save-as-playlist can forward it without re-deriving the type.
///
/// Deserialization is **manual** rather than `#[serde(untagged)]`: an untagged
/// enum tries variants in declaration order, and because every optional field
/// on both variants defaults, an episode JSON would happily deserialize as a
/// `Track`. We instead branch on Spotify's `type` discriminator (falling back
/// to the presence of `show`, which only episodes carry).
///
/// Not boxed: at ~544 bytes the enum is cheap to clone for list rendering, and
/// boxing would add an allocation per queue row for no benefit.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum QueueItem {
    Track(Track),
    Episode(super::episode::Episode),
}

impl<'de> Deserialize<'de> for QueueItem {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::Error as _;
        let value = serde_json::Value::deserialize(deserializer)?;

        let is_episode = value.get("type").and_then(|t| t.as_str()) == Some("episode")
            || value.get("show").is_some();

        if is_episode {
            serde_json::from_value(value)
                .map(Self::Episode)
                .map_err(D::Error::custom)
        } else {
            serde_json::from_value(value)
                .map(Self::Track)
                .map_err(D::Error::custom)
        }
    }
}

impl QueueItem {
    pub fn uri(&self) -> &str {
        match self {
            Self::Track(t) => &t.uri,
            Self::Episode(e) => &e.uri,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Track(t) => &t.name,
            Self::Episode(e) => &e.name,
        }
    }

    pub fn media_type(&self) -> MediaType {
        match self {
            Self::Track(_) => MediaType::Track,
            Self::Episode(_) => MediaType::Episode,
        }
    }

    pub fn duration_ms(&self) -> Option<u64> {
        match self {
            Self::Track(t) => t.duration_ms,
            Self::Episode(e) => Some(e.duration_ms),
        }
    }

    /// Subtitle: artist line for tracks, show name for episodes.
    pub fn subtitle(&self) -> String {
        match self {
            Self::Track(t) => t.artist_line(),
            Self::Episode(e) => e.show_name(),
        }
    }

    pub fn artwork_url(&self) -> Option<&str> {
        match self {
            Self::Track(t) => t.artwork().map(|i| i.url.as_str()),
            Self::Episode(e) => e.artwork_url(),
        }
    }

    /// Local files cannot be inserted into a playlist.
    pub fn is_playlistable(&self) -> bool {
        match self {
            Self::Track(t) => t.is_playlistable(),
            Self::Episode(_) => MediaType::uri_is_playlistable(self.uri()),
        }
    }
}

impl Queue {
    /// URIs safe to send to `POST /playlists/{id}/items`.
    ///
    /// Filters out local files and non track/episode entries; callers should
    /// surface `skipped` so the user knows items were omitted.
    pub fn playlistable_uris(&self) -> Vec<String> {
        self.queue
            .iter()
            .filter(|i| i.is_playlistable())
            .map(|i| i.uri().to_string())
            .collect()
    }

    /// How many queue entries were skipped by [`Self::playlistable_uris`].
    pub fn skipped_count(&self) -> usize {
        self.queue
            .len()
            .saturating_sub(self.playlistable_uris().len())
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_queue_reorder_is_unavailable() {
        let c = QueueCapability::playback_queue_reorder();
        assert!(!c.is_supported());
        assert!(c.reason().unwrap().contains("reorder"));
    }

    #[test]
    fn playback_queue_clear_is_unavailable() {
        let c = QueueCapability::playback_queue_clear();
        assert!(!c.is_supported());
        assert!(c.reason().unwrap().contains("clear"));
    }

    #[test]
    fn playlist_reorder_and_clear_are_supported() {
        assert!(QueueCapability::playlist_item_reorder().is_supported());
        assert!(QueueCapability::playlist_item_clear().is_supported());
    }

    #[test]
    fn queue_deserializes_tracks_and_episodes() {
        let json = r#"{
            "currently_playing": {
                "id":"t1","name":"Song","uri":"spotify:track:t1","type":"track",
                "artists":[],"duration_ms":1000,"is_local":false
            },
            "queue": [
                {"id":"t2","name":"Next","uri":"spotify:track:t2","type":"track","artists":[],"is_local":false},
                {"id":"e1","name":"Ep","uri":"spotify:episode:e1","type":"episode","duration_ms":5000,
                 "show":{"id":"s","name":"Show","uri":"spotify:show:s"}}
            ]
        }"#;
        let q: Queue = serde_json::from_str(json).expect("queue must parse");
        assert_eq!(q.len(), 2);
        assert!(matches!(q.currently_playing, Some(QueueItem::Track(_))));
        assert!(matches!(&q.queue[1], QueueItem::Episode(_)));
        assert_eq!(q.queue[1].name(), "Ep");
        assert_eq!(q.queue[1].subtitle(), "Show");
    }

    #[test]
    fn episodes_without_type_field_are_detected_by_show() {
        // Some payloads omit `type` but always carry `show` on episodes.
        let json = r#"{"queue":[
            {"id":"e1","name":"Ep","uri":"spotify:episode:e1","duration_ms":5000,
             "show":{"id":"s","name":"Show","uri":"spotify:show:s"}}
        ]}"#;
        let q: Queue = serde_json::from_str(json).unwrap();
        assert!(matches!(&q.queue[0], QueueItem::Episode(_)));
    }

    #[test]
    fn tracks_without_type_field_are_not_mistaken_for_episodes() {
        let json = r#"{"queue":[
            {"id":"t1","name":"A","uri":"spotify:track:t1","artists":[],"is_local":false}
        ]}"#;
        let q: Queue = serde_json::from_str(json).unwrap();
        assert!(matches!(&q.queue[0], QueueItem::Track(_)));
    }

    #[test]
    fn empty_queue_parses() {
        let q: Queue = serde_json::from_str(r#"{"queue":[]}"#).unwrap();
        assert!(q.is_empty());
        assert_eq!(q.currently_playing, None);
    }

    #[test]
    fn local_files_are_skipped_when_building_playlist_uris() {
        let json = r#"{"queue":[
            {"id":"t1","name":"A","uri":"spotify:track:t1","artists":[],"is_local":false},
            {"id":"t2","name":"B","uri":"spotify:local:X:Y:Z:1","artists":[],"is_local":true}
        ]}"#;
        let q: Queue = serde_json::from_str(json).unwrap();
        let uris = q.playlistable_uris();
        assert_eq!(uris, vec!["spotify:track:t1".to_string()]);
        assert_eq!(q.skipped_count(), 1);
    }

    #[test]
    fn fully_local_queue_yields_no_uris() {
        let json = r#"{"queue":[
            {"id":"t2","name":"B","uri":"spotify:local:X:Y:Z:1","artists":[],"is_local":true}
        ]}"#;
        let q: Queue = serde_json::from_str(json).unwrap();
        assert!(q.playlistable_uris().is_empty());
        assert_eq!(q.skipped_count(), 1);
    }

    #[test]
    fn capability_display_is_human_readable() {
        let c = QueueCapability::playback_queue_reorder();
        assert!(c.to_string().starts_with("Unavailable:"));
        assert_eq!(QueueCapability::Supported.to_string(), "Supported");
    }
}
