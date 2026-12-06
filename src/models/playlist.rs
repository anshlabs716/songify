//! Playlist model.
//!
//! Playlist **items** support reorder and replace via
//! `PUT /playlists/{id}/items` (plan §3) — unlike the active playback queue.
//! Fields removed or made nullable by the February 2026 changes stay `Option`.

use serde::{Deserialize, Serialize};

use super::images::Image;
use super::user::UserProfile;
use super::{SpotifyId, SpotifyUri};

/// A playlist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: SpotifyId,
    pub name: String,
    pub uri: SpotifyUri,

    #[serde(default)]
    pub description: Option<String>,

    #[serde(default)]
    pub images: Vec<Image>,

    #[serde(default)]
    pub owner: Option<UserProfile>,

    /// `public` is nullable for collaborative/private playlists.
    #[serde(default)]
    pub public: Option<bool>,

    #[serde(default)]
    pub collaborative: bool,

    /// Total item count. `None` when Spotify omitted it.
    #[serde(default)]
    pub total_tracks: Option<u32>,

    /// Snapshot id required for reorder/replace operations.
    #[serde(default)]
    pub snapshot_id: Option<String>,

    #[serde(default)]
    pub external_urls: std::collections::HashMap<String, String>,
}

impl Playlist {
    pub fn artwork_for(&self, min_px: u32) -> Option<&Image> {
        Image::best_for(&self.images, min_px)
    }

    /// Whether the current user may edit items (owner or collaborative).
    ///
    /// Spotify enforces this server-side too; this only drives whether the
    /// reorder/remove controls are enabled in the UI.
    pub fn is_editable_by(&self, current_user_id: &str) -> bool {
        if self.collaborative {
            return true;
        }
        self.owner.as_ref().is_some_and(|o| o.id == current_user_id)
    }

    /// Visibility label for badges.
    pub fn visibility_label(&self) -> &'static str {
        match self.public {
            Some(true) => "Public",
            Some(false) => "Private",
            None => "Playlist",
        }
    }

    /// Track count label, or `None` when the API did not supply a count.
    pub fn track_count_label(&self) -> Option<String> {
        self.total_tracks
            .map(|n| format!("{n} track{}", if n == 1 { "" } else { "s" }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODERN_PLAYLIST: &str = r#"{
        "id": "37i9dQZF1DXcBWIGoYBM5M",
        "name": "Today's Top Hits",
        "uri": "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M",
        "description": "The hottest tracks",
        "images": [{"url":"https://i.scdn.co/image/p","width":640,"height":640}],
        "owner": {"id":"spotify","display_name":"Spotify","uri":"spotify:user:spotify","type":"user","external_urls":{}},
        "public": true,
        "collaborative": false,
        "snapshot_id": "snap123"
    }"#;

    #[test]
    fn parses_playlist_without_total_tracks() {
        let p: Playlist = serde_json::from_str(MODERN_PLAYLIST).expect("playlist must parse");
        assert_eq!(p.total_tracks, None);
        assert_eq!(p.track_count_label(), None);
        assert_eq!(p.snapshot_id.as_deref(), Some("snap123"));
    }

    #[test]
    fn parses_playlist_with_total_tracks() {
        let json =
            MODERN_PLAYLIST.replace("\"snapshot_id\"", "\"total_tracks\": 42, \"snapshot_id\"");
        let p: Playlist = serde_json::from_str(&json).unwrap();
        assert_eq!(p.track_count_label().as_deref(), Some("42 tracks"));
    }

    #[test]
    fn singular_track_label() {
        let json =
            MODERN_PLAYLIST.replace("\"snapshot_id\"", "\"total_tracks\": 1, \"snapshot_id\"");
        let p: Playlist = serde_json::from_str(&json).unwrap();
        assert_eq!(p.track_count_label().as_deref(), Some("1 track"));
    }

    #[test]
    fn owner_editability() {
        let p: Playlist = serde_json::from_str(MODERN_PLAYLIST).unwrap();
        assert!(p.is_editable_by("spotify"));
        assert!(!p.is_editable_by("someone-else"));
    }

    #[test]
    fn collaborative_is_editable_by_anyone() {
        let json = MODERN_PLAYLIST.replace("\"collaborative\": false", "\"collaborative\": true");
        let p: Playlist = serde_json::from_str(&json).unwrap();
        assert!(p.is_editable_by("anyone"));
    }

    #[test]
    fn visibility_labels() {
        let p: Playlist = serde_json::from_str(MODERN_PLAYLIST).unwrap();
        assert_eq!(p.visibility_label(), "Public");

        let private = MODERN_PLAYLIST.replace("\"public\": true", "\"public\": false");
        let p: Playlist = serde_json::from_str(&private).unwrap();
        assert_eq!(p.visibility_label(), "Private");

        let unknown = MODERN_PLAYLIST.replace("\"public\": true,", "");
        let p: Playlist = serde_json::from_str(&unknown).unwrap();
        assert_eq!(p.visibility_label(), "Playlist");
    }

    #[test]
    fn artwork_lookup() {
        let p: Playlist = serde_json::from_str(MODERN_PLAYLIST).unwrap();
        assert!(p.artwork_for(300).is_some());
    }
}
