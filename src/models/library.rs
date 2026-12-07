//! Library wrapper models: items carrying an `added_at` timestamp.
//!
//! Spotify wraps library entries (`GET /me/tracks`, `/me/albums`) and
//! playlist items (`GET /playlists/{id}/items`) in an envelope. These mirror
//! those envelopes; a `null` inner object is preserved as `None` because
//! Spotify returns it for playlist items that have been removed but not yet
//! compacted out of the snapshot.

use serde::{Deserialize, Serialize};

use super::album::Album;
use super::episode::Episode;
use super::pager::Page;
use super::queue::QueueItem;
use super::track::Track;

/// An item saved in the user's library, from `GET /me/tracks`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTrack {
    #[serde(default)]
    pub added_at: Option<String>,

    pub track: Track,
}

/// An album saved in the user's library, from `GET /me/albums`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedAlbum {
    #[serde(default)]
    pub added_at: Option<String>,

    pub album: Album,
}

/// An episode saved in the user's library, from `GET /me/episodes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedEpisode {
    #[serde(default)]
    pub added_at: Option<String>,

    pub episode: Episode,
}

/// One entry of `GET /me/player/recently-played`.
///
/// The response wraps each play in `{track, played_at, context}` rather than
/// returning a bare track, so deserializing it as `Page<Track>` fails on the
/// missing `id` field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentlyPlayedItem {
    pub track: Track,

    #[serde(default)]
    pub played_at: Option<String>,
}

/// A page of recently-played entries.
pub type RecentlyPlayed = Page<RecentlyPlayedItem>;

/// One row of a playlist, from `GET /playlists/{id}/items`.
///
/// `track` is nullable: Spotify returns `null` for items removed from the
/// underlying album/track while they still occupy a playlist slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaylistItem {
    #[serde(default)]
    pub added_at: Option<String>,

    #[serde(default)]
    pub track: Option<QueueItem>,
}

impl PlaylistItem {
    /// The playable object, or `None` for a tombstoned (`null`) entry.
    pub fn playable(&self) -> Option<&QueueItem> {
        self.track.as_ref()
    }

    /// Whether this row still references real media.
    pub fn is_available(&self) -> bool {
        self.track.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK_JSON: &str =
        r#"{"id":"t","name":"Song","uri":"spotify:track:t","artists":[],"is_local":false}"#;

    #[test]
    fn saved_track_parses() {
        let json = format!(r#"{{"added_at":"2024-02-03T04:05:06Z","track":{TRACK_JSON}}}"#);
        let s: SavedTrack = serde_json::from_str(&json).expect("saved track must parse");
        assert_eq!(s.added_at.as_deref(), Some("2024-02-03T04:05:06Z"));
        assert_eq!(s.track.name, "Song");
    }

    #[test]
    fn saved_track_parses_without_added_at() {
        let json = format!(r#"{{"track":{TRACK_JSON}}}"#);
        let s: SavedTrack = serde_json::from_str(&json).unwrap();
        assert_eq!(s.added_at, None);
    }

    #[test]
    fn saved_album_parses() {
        let album = r#"{"id":"a","name":"Album","uri":"spotify:album:a"}"#;
        let json = format!(r#"{{"added_at":"2024-01-01T00:00:00Z","album":{album}}}"#);
        let s: SavedAlbum = serde_json::from_str(&json).expect("saved album must parse");
        assert_eq!(s.album.name, "Album");
        assert!(s.added_at.is_some());
    }

    #[test]
    fn playlist_item_parses_with_track() {
        let json = format!(r#"{{"added_at":"2024-01-01T00:00:00Z","track":{TRACK_JSON}}}"#);
        let p: PlaylistItem = serde_json::from_str(&json).expect("item must parse");
        assert!(p.is_available());
        assert_eq!(p.playable().unwrap().name(), "Song");
    }

    #[test]
    fn playlist_item_parses_with_null_track() {
        // Spotify returns null for removed/tombstoned playlist entries.
        let json = r#"{"added_at":null,"track":null}"#;
        let p: PlaylistItem = serde_json::from_str(json).expect("null item must parse");
        assert!(!p.is_available());
        assert_eq!(p.playable(), None);
        assert_eq!(p.added_at, None);
    }

    #[test]
    fn playlist_item_parses_episode_entry() {
        let episode = r#"{"id":"e","name":"Ep","uri":"spotify:episode:e","type":"episode",
                         "duration_ms":60000,"show":{"id":"s","name":"Show","uri":"spotify:show:s"}}"#;
        let json = format!(r#"{{"track":{episode}}}"#);
        let p: PlaylistItem = serde_json::from_str(&json).expect("episode item must parse");
        assert!(p.is_available());
        assert_eq!(p.playable().unwrap().name(), "Ep");
    }

    #[test]
    fn recently_played_item_parses_the_wrapped_shape() {
        // Spotify wraps the track; a bare Track deserialization would fail.
        let json = format!(r#"{{"played_at":"2024-03-04T05:06:07Z","track":{TRACK_JSON}}}"#);
        let item: RecentlyPlayedItem =
            serde_json::from_str(&json).expect("wrapped track must parse");
        assert_eq!(item.track.name, "Song");
        assert_eq!(item.played_at.as_deref(), Some("2024-03-04T05:06:07Z"));
    }

    #[test]
    fn recently_played_item_parses_without_played_at() {
        let json = format!(r#"{{"track":{TRACK_JSON}}}"#);
        let item: RecentlyPlayedItem = serde_json::from_str(&json).expect("must parse");
        assert_eq!(item.played_at, None);
    }

    #[test]
    fn recently_played_page_does_not_accept_a_bare_track() {
        // Guards against regressing to `Page<Track>`: the wrapper shape must
        // be required, otherwise we would silently drop play timestamps.
        let bare = format!(r#"{{"items":[{TRACK_JSON}],"total":1}}"#);
        let parsed = serde_json::from_str::<RecentlyPlayed>(&bare);
        assert!(parsed.is_err(), "a bare track must not parse as an entry");
    }

    #[test]
    fn saved_episode_parses() {
        let episode = r#"{"id":"e","name":"Ep","uri":"spotify:episode:e"}"#;
        let json = format!(r#"{{"added_at":"2024-05-06T07:08:09Z","episode":{episode}}}"#);
        let s: SavedEpisode = serde_json::from_str(&json).unwrap();
        assert_eq!(s.episode.name, "Ep");
        assert!(s.added_at.is_some());
    }
}
