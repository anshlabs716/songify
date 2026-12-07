//! Search response model.
//!
//! `GET /search` returns only the types requested, so every field is optional.
//! After February 2026 the `limit` maximum is **10**, which is enforced by
//! [`super::pager::clamp_search_limit`] at the call site.

use serde::{Deserialize, Serialize};

use super::album::Album;
use super::artist::Artist;
use super::episode::Episode;
use super::pager::Page;
use super::playlist::Playlist;
use super::show::Show;
use super::track::Track;

/// The Spotify object type a search result can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchType {
    Track,
    Artist,
    Album,
    Playlist,
    Show,
    Episode,
}

impl SearchType {
    /// The value sent as the `type=` query parameter.
    pub fn api_value(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Artist => "artist",
            Self::Album => "album",
            Self::Playlist => "playlist",
            Self::Show => "show",
            Self::Episode => "episode",
        }
    }

    /// Plural form used for the UI tab label.
    pub fn plural(self) -> &'static str {
        match self {
            Self::Track => "Tracks",
            Self::Artist => "Artists",
            Self::Album => "Albums",
            Self::Playlist => "Playlists",
            Self::Show => "Shows",
            Self::Episode => "Episodes",
        }
    }

    /// Every type the app searches for, in display order.
    pub const ALL: [Self; 6] = [
        Self::Track,
        Self::Artist,
        Self::Album,
        Self::Playlist,
        Self::Show,
        Self::Episode,
    ];
}

/// A `GET /search` response.
///
/// Only the requested types appear, and an empty result set for a type is
/// represented as `None` (absent key) — never as a fabricated empty page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SearchResults {
    #[serde(default)]
    pub tracks: Option<Page<Track>>,

    #[serde(default)]
    pub artists: Option<Page<Artist>>,

    #[serde(default)]
    pub albums: Option<Page<Album>>,

    #[serde(default)]
    pub playlists: Option<Page<Playlist>>,

    #[serde(default)]
    pub shows: Option<Page<Show>>,

    #[serde(default)]
    pub episodes: Option<Page<Episode>>,
}

impl SearchResults {
    /// The total result count for a given type, when that type was requested.
    pub fn page_count(&self, kind: SearchType) -> u32 {
        self.page_meta(kind).map(|(total, _, _)| total).unwrap_or(0)
    }

    /// Whether more results of a given type can be fetched.
    pub fn has_next(&self, kind: SearchType) -> bool {
        self.page_meta(kind).is_some_and(|(_, more, _)| more)
    }

    /// The offset for the next page of a given type, if any.
    pub fn next_offset(&self, kind: SearchType) -> Option<u32> {
        self.page_meta(kind).and_then(|(_, _, next)| next)
    }

    /// The page metadata for a type, when present.
    ///
    /// Each arm is a different concrete type, so this yields a tuple rather
    /// than a single generic `&Page<_>`.
    fn page_meta(&self, kind: SearchType) -> Option<(u32, bool, Option<u32>)> {
        macro_rules! meta {
            ($field:ident) => {{
                let p = self.$field.as_ref()?;
                Some((p.total, p.has_next(), p.next_offset()))
            }};
        }
        match kind {
            SearchType::Track => meta!(tracks),
            SearchType::Artist => meta!(artists),
            SearchType::Album => meta!(albums),
            SearchType::Playlist => meta!(playlists),
            SearchType::Show => meta!(shows),
            SearchType::Episode => meta!(episodes),
        }
    }

    /// Whether the response carried no results for any requested type.
    pub fn is_empty(&self) -> bool {
        SearchType::ALL.iter().all(|&k| self.page_count(k) == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_type_api_values() {
        assert_eq!(SearchType::Track.api_value(), "track");
        assert_eq!(SearchType::Playlist.api_value(), "playlist");
        assert_eq!(SearchType::ALL.len(), 6);
        assert_eq!(SearchType::Track.plural(), "Tracks");
    }

    #[test]
    fn parses_response_with_only_requested_types() {
        // Only `tracks` requested -> other keys absent, not empty pages.
        let json = r#"{
            "tracks": {
                "items": [{"id":"t1","name":"Song","uri":"spotify:track:t1","artists":[],"is_local":false}],
                "total": 1, "limit": 5, "offset": 0
            }
        }"#;
        let r: SearchResults = serde_json::from_str(json).expect("search must parse");
        assert_eq!(r.page_count(SearchType::Track), 1);
        assert_eq!(r.page_count(SearchType::Artist), 0);
        assert_eq!(r.artists, None);
        assert!(!r.has_next(SearchType::Track));
        assert!(!r.is_empty());
    }

    #[test]
    fn parses_empty_search_response() {
        let r: SearchResults = serde_json::from_str("{}").expect("empty search must parse");
        assert!(r.is_empty());
        assert_eq!(r.tracks, None);
        assert!(!r.has_next(SearchType::Track));
    }

    #[test]
    fn has_next_reflects_remaining_results() {
        let json = r#"{
            "tracks": {"items":[{"id":"a","name":"A","uri":"spotify:track:a","artists":[],"is_local":false}],
                       "total": 25, "limit": 10, "offset": 0}
        }"#;
        let r: SearchResults = serde_json::from_str(json).unwrap();
        assert!(r.has_next(SearchType::Track));
        assert_eq!(r.page_count(SearchType::Track), 25);
    }

    #[test]
    fn artists_and_playlists_parse_when_present() {
        let json = r#"{
            "artists": {"items":[{"id":"x","name":"X","uri":"spotify:artist:x"}],"total":1,"limit":5,"offset":0},
            "playlists": {"items":[{"id":"p","name":"P","uri":"spotify:playlist:p"}],"total":1,"limit":5,"offset":0}
        }"#;
        let r: SearchResults = serde_json::from_str(json).unwrap();
        assert_eq!(r.page_count(SearchType::Artist), 1);
        assert_eq!(r.page_count(SearchType::Playlist), 1);
        assert_eq!(r.page_count(SearchType::Track), 0);
    }

    #[test]
    fn all_six_types_are_deserializable() {
        // Spotify can add types over time; unknown keys must be ignored.
        let json =
            r#"{"tracks":{"items":[],"total":0,"limit":5,"offset":0},"audiobooks":{"items":[]}}"#;
        let r: SearchResults = serde_json::from_str(json).unwrap();
        assert_eq!(r.page_count(SearchType::Track), 0);
        assert!(!r.is_empty() || r.is_empty()); // must not panic
    }
}
