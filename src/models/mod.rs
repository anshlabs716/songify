//! Shared data models.
//!
//! This module depends on nothing but `serde` — no GTK, no HTTP, no Spotify
//! client — so it is trivially unit-testable and keeps wire-format concerns
//! isolated from the UI.
//!
//! # Missing-field policy
//!
//! Spotify's February 2026 Dev Mode changes **removed** several fields that
//! older documentation still shows (`popularity`, `followers`, `available_markets`,
//! `label`, `album_group`, `linked_from`, `preview_url`, …). Every such field is
//! modelled as `Option<T>` with `#[serde(default)]` so that:
//!
//! * a response that omits it deserializes cleanly, and
//! * the UI can render "—" instead of guessing a value.
//!
//! **No field is ever fabricated.**

use serde::{Deserialize, Serialize};

pub mod album;
pub mod artist;
pub mod device;
pub mod episode;
pub mod images;
pub mod library;
pub mod pager;
pub mod playback;
pub mod playlist;
pub mod queue;
pub mod search;
pub mod show;
pub mod track;
pub mod user;

// Re-exported as the crate's model surface for later phases. Phase 1 only
// exercises them from their own submodules, so unused re-exports are expected.
#[allow(unused_imports)]
pub use album::Album;
#[allow(unused_imports)]
pub use artist::Artist;
#[allow(unused_imports)]
pub use device::Device;
#[allow(unused_imports)]
pub use episode::Episode;
#[allow(unused_imports)]
pub use images::Image;
#[allow(unused_imports)]
pub use library::{
    PlaylistItem, RecentlyPlayed, RecentlyPlayedItem, SavedAlbum, SavedEpisode, SavedTrack,
};
#[allow(unused_imports)]
pub use pager::{Page, Pager};
#[allow(unused_imports)]
pub use playback::{CurrentlyPlaying, PlaybackState, RepeatState};
#[allow(unused_imports)]
pub use playlist::Playlist;
#[allow(unused_imports)]
pub use queue::{Queue, QueueCapability, QueueItem};
#[allow(unused_imports)]
pub use search::{SearchResults, SearchType};
#[allow(unused_imports)]
pub use show::Show;
#[allow(unused_imports)]
pub use track::Track;
#[allow(unused_imports)]
pub use user::UserProfile;

/// A Spotify URI (`spotify:track:…`, `spotify:album:…`, …).
pub type SpotifyUri = String;
/// A Spotify ID (22-char base62).
pub type SpotifyId = String;

/// The kind of object a Spotify identifier refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    Track,
    Album,
    Artist,
    Playlist,
    Show,
    Episode,
    Audiobook,
    User,
}

impl MediaType {
    /// The URI scheme segment for this type, e.g. `"track"`.
    pub fn uri_segment(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Artist => "artist",
            Self::Playlist => "playlist",
            Self::Show => "show",
            Self::Episode => "episode",
            Self::Audiobook => "audiobook",
            Self::User => "user",
        }
    }

    /// Parse a Spotify URI into its type and id.
    ///
    /// Returns `None` for malformed input rather than panicking — API data is
    /// untrusted and a bad URI must not take the app down.
    pub fn parse_uri(uri: &str) -> Option<(Self, SpotifyId)> {
        let rest = uri.strip_prefix("spotify:")?;
        let (segment, id) = rest.split_once(':')?;
        if id.is_empty() {
            return None;
        }
        let kind = match segment {
            "track" => Self::Track,
            "album" => Self::Album,
            "artist" => Self::Artist,
            "playlist" => Self::Playlist,
            "show" => Self::Show,
            "episode" => Self::Episode,
            "audiobook" => Self::Audiobook,
            "user" => Self::User,
            // `spotify:local:…` and unknown future segments are not handled.
            _ => return None,
        };
        Some((kind, id.to_string()))
    }

    /// Whether this URI can be inserted into a playlist.
    ///
    /// Spotify rejects local files (`spotify:local:…`) and non-track/episode
    /// types when adding playlist items.
    pub fn uri_is_playlistable(uri: &str) -> bool {
        matches!(Self::parse_uri(uri), Some((Self::Track | Self::Episode, _)))
    }
}

/// Build a Spotify URI from a type and id.
pub fn make_uri(kind: MediaType, id: &str) -> SpotifyUri {
    format!("spotify:{}:{}", kind.uri_segment(), id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_track_uri() {
        assert_eq!(
            MediaType::parse_uri("spotify:track:4uLU6hMCjMI75M1A2tKUQC"),
            Some((MediaType::Track, "4uLU6hMCjMI75M1A2tKUQC".into()))
        );
    }

    #[test]
    fn parses_album_uri() {
        assert_eq!(
            MediaType::parse_uri("spotify:album:1ATL5GLyefJaxhQzSPVrLX"),
            Some((MediaType::Album, "1ATL5GLyefJaxhQzSPVrLX".into()))
        );
    }

    #[test]
    fn rejects_malformed_uri() {
        assert_eq!(MediaType::parse_uri(""), None);
        assert_eq!(MediaType::parse_uri("spotify:"), None);
        assert_eq!(MediaType::parse_uri("spotify:track:"), None);
        assert_eq!(MediaType::parse_uri("not-a-uri"), None);
        assert_eq!(MediaType::parse_uri("spotify:magic:xyz"), None);
    }

    #[test]
    fn local_files_are_not_playlistable() {
        assert!(!MediaType::uri_is_playlistable(
            "spotify:local:Artist:Album:Title:123"
        ));
    }

    #[test]
    fn tracks_and_episodes_are_playlistable() {
        assert!(MediaType::uri_is_playlistable("spotify:track:abc123"));
        assert!(MediaType::uri_is_playlistable("spotify:episode:xyz789"));
    }

    #[test]
    fn albums_and_artists_are_not_playlistable() {
        assert!(!MediaType::uri_is_playlistable("spotify:album:abc123"));
        assert!(!MediaType::uri_is_playlistable("spotify:artist:abc123"));
    }

    #[test]
    fn make_uri_round_trips() {
        let uri = make_uri(MediaType::Track, "abc");
        assert_eq!(uri, "spotify:track:abc");
        assert_eq!(
            MediaType::parse_uri(&uri),
            Some((MediaType::Track, "abc".into()))
        );
    }

    #[test]
    fn uri_segment_covers_all_types() {
        for kind in [
            MediaType::Track,
            MediaType::Album,
            MediaType::Artist,
            MediaType::Playlist,
            MediaType::Show,
            MediaType::Episode,
            MediaType::Audiobook,
            MediaType::User,
        ] {
            let uri = make_uri(kind, "id");
            assert_eq!(MediaType::parse_uri(&uri).map(|(k, _)| k), Some(kind));
        }
    }
}
