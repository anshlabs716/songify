//! Artist models.
//!
//! **Removed fields (Feb 2026):** `followers`, `popularity`.
//! Related-artists endpoint is **deprecated** — the client must degrade
//! gracefully rather than fail the whole artist page.

use serde::{Deserialize, Serialize};

use super::images::Image;
use super::{SpotifyId, SpotifyUri};

/// Reduced artist as embedded in tracks/albums.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimplifiedArtist {
    pub id: SpotifyId,
    pub name: String,
    pub uri: SpotifyUri,

    #[serde(default)]
    pub external_urls: std::collections::HashMap<String, String>,
}

/// Full artist from `GET /artists/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Artist {
    pub id: SpotifyId,
    pub name: String,
    pub uri: SpotifyUri,

    #[serde(default)]
    pub images: Vec<Image>,

    /// Spotify supplies genres only for a subset of artists.
    #[serde(default)]
    pub genres: Vec<String>,

    /// **Removed** Feb 2026 — never invent a follower count.
    #[serde(default)]
    pub followers: Option<Followers>,

    /// **Removed** Feb 2026 — never invent a popularity score.
    #[serde(default)]
    pub popularity: Option<u8>,

    #[serde(default)]
    pub external_urls: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Followers {
    #[serde(default)]
    pub total: u32,
}

/// The Spotify Web API has **no artist biography endpoint**.
///
/// Encoded as a typed constant so no code path can accidentally claim one
/// exists; the UI renders the genre list in its place.
pub const ARTIST_BIOGRAPHY_AVAILABLE: bool = false;

/// Whether the related-artists endpoint should be attempted.
///
/// `GET /artists/{id}/related-artists` is **deprecated** but still responds.
/// We attempt it and hide the section on failure instead of erroring.
pub const RELATED_ARTISTS_DEPRECATED: bool = true;

impl Artist {
    pub fn artwork_for(&self, min_px: u32) -> Option<&Image> {
        Image::best_for(&self.images, min_px)
    }

    /// Genre line for the subtitle, or `None` when Spotify gave us nothing.
    pub fn genre_line(&self) -> Option<String> {
        if self.genres.is_empty() {
            None
        } else {
            Some(self.genres.join(" · "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Post-Feb-2026 artist: no `followers`, no `popularity`.
    const MODERN_ARTIST: &str = r#"{
        "id": "2wY79sveu1Zwh7VKbFurfl",
        "name": "Daft Punk",
        "uri": "spotify:artist:2wY79sveu1Zwh7VKbFurfl",
        "images": [{"url":"https://i.scdn.co/image/y","width":640,"height":640}],
        "genres": ["electronic", "house"],
        "external_urls": {"spotify":"https://open.spotify.com/artist/x"}
    }"#;

    #[test]
    fn deserializes_without_removed_fields() {
        let a: Artist = serde_json::from_str(MODERN_ARTIST).expect("modern artist must parse");
        assert_eq!(a.name, "Daft Punk");
        assert_eq!(a.followers, None);
        assert_eq!(a.popularity, None);
    }

    #[test]
    fn deserializes_legacy_artist_with_followers() {
        let legacy = MODERN_ARTIST.replace(
            "\"genres\"",
            "\"followers\":{\"total\":1234567},\"popularity\":91,\"genres\"",
        );
        let a: Artist = serde_json::from_str(&legacy).unwrap();
        assert_eq!(a.followers.map(|f| f.total), Some(1_234_567));
        assert_eq!(a.popularity, Some(91));
    }

    #[test]
    fn genre_line_is_none_when_empty() {
        let a: Artist = serde_json::from_str(MODERN_ARTIST).unwrap();
        assert_eq!(a.genre_line().as_deref(), Some("electronic · house"));

        let no_genres = MODERN_ARTIST.replace("\"electronic\", \"house\"", "");
        let b: Artist = serde_json::from_str(&no_genres).unwrap();
        assert_eq!(b.genre_line(), None);
    }

    #[test]
    fn biography_is_documented_as_unavailable() {
        // Compile-time guard against anyone "adding" a bio field later.
        const { assert!(!ARTIST_BIOGRAPHY_AVAILABLE) };
    }

    #[test]
    fn related_artists_flag_documents_deprecation() {
        const { assert!(RELATED_ARTISTS_DEPRECATED) };
    }

    #[test]
    fn artwork_lookup_works() {
        let a: Artist = serde_json::from_str(MODERN_ARTIST).unwrap();
        assert!(a.artwork_for(300).is_some());
        assert!(a.artwork_for(640).is_some());
    }
}
