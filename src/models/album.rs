//! Album models.
//!
//! **Removed fields (Feb 2026):** `album_group`, `available_markets`, `label`,
//! `popularity`. Modelled as `Option` + `#[serde(default)]`.

use serde::{Deserialize, Serialize};

use super::artist::SimplifiedArtist;
use super::images::Image;
use super::{SpotifyId, SpotifyUri};

/// Album as embedded in a track/queue payload (reduced fields).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimplifiedAlbum {
    pub id: SpotifyId,
    pub name: String,
    pub uri: SpotifyUri,

    #[serde(default)]
    pub album_type: Option<String>,

    #[serde(default)]
    pub images: Vec<Image>,

    #[serde(default)]
    pub artists: Vec<SimplifiedArtist>,

    #[serde(default)]
    pub release_date: Option<String>,

    #[serde(default)]
    pub release_date_precision: Option<String>,

    #[serde(default)]
    pub total_tracks: Option<u32>,

    /// **Removed** Feb 2026.
    #[serde(default)]
    pub album_group: Option<String>,

    /// **Removed** Feb 2026.
    #[serde(default)]
    pub available_markets: Option<Vec<String>>,

    /// **Removed** Feb 2026.
    #[serde(default)]
    pub label: Option<String>,

    /// **Removed** Feb 2026.
    #[serde(default)]
    pub popularity: Option<u8>,

    #[serde(default)]
    pub restrictions: Option<super::track::Restriction>,
}

/// Full album from `GET /albums/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Album {
    pub id: SpotifyId,
    pub name: String,
    pub uri: SpotifyUri,

    #[serde(default)]
    pub album_type: Option<String>,

    #[serde(default)]
    pub images: Vec<Image>,

    #[serde(default)]
    pub artists: Vec<SimplifiedArtist>,

    #[serde(default)]
    pub release_date: Option<String>,

    #[serde(default)]
    pub release_date_precision: Option<String>,

    #[serde(default)]
    pub total_tracks: Option<u32>,

    #[serde(default)]
    pub label: Option<String>,

    #[serde(default)]
    pub copyright: Vec<Copyright>,

    #[serde(default)]
    pub genres: Vec<String>,

    #[serde(default)]
    pub popularity: Option<u8>,

    #[serde(default)]
    pub external_urls: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copyright {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub r#type: Option<String>,
}

impl Album {
    /// Best artwork for a given target width.
    pub fn artwork_for(&self, min_px: u32) -> Option<&Image> {
        Image::best_for(&self.images, min_px)
    }

    /// Release year as displayed, when Spotify supplied a date.
    pub fn release_year(&self) -> Option<&str> {
        self.release_date.as_deref().and_then(|d| d.get(..4))
    }

    /// Artist names joined for a subtitle line.
    pub fn artist_line(&self) -> String {
        self.artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Track count as displayed, when Spotify supplied one.
    pub fn track_count_label(&self) -> Option<String> {
        self.total_tracks
            .map(|n| format!("{n} track{}", if n == 1 { "" } else { "s" }))
    }
}

impl SimplifiedAlbum {
    pub fn artwork_for(&self, min_px: u32) -> Option<&Image> {
        Image::best_for(&self.images, min_px)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Post-Feb-2026 album: no `label`, no `popularity`, no `album_group`.
    const MODERN_ALBUM: &str = r#"{
        "id": "1ATL5GLyefJaxhQzSPVrLX",
        "name": "Random Access Memories",
        "uri": "spotify:album:1ATL5GLyefJaxhQzSPVrLX",
        "album_type": "album",
        "images": [{"url":"https://i.scdn.co/image/x","width":640,"height":640}],
        "artists": [{"id":"d","name":"Daft Punk","uri":"spotify:artist:d","type":"artist"}],
        "release_date": "2013-05-17",
        "release_date_precision": "day",
        "total_tracks": 13
    }"#;

    #[test]
    fn deserializes_without_removed_fields() {
        let a: Album = serde_json::from_str(MODERN_ALBUM).expect("modern album must parse");
        assert_eq!(a.name, "Random Access Memories");
        assert_eq!(a.label, None);
        assert_eq!(a.popularity, None);
        // `album_group` only exists on the simplified payload.
        assert_eq!(
            serde_json::from_str::<SimplifiedAlbum>(MODERN_ALBUM)
                .unwrap()
                .album_group,
            None
        );
    }

    #[test]
    fn deserializes_legacy_album_with_label_and_popularity() {
        let legacy = MODERN_ALBUM.replace(
            "\"total_tracks\": 13",
            "\"total_tracks\": 13, \"label\":\"Columbia\", \"popularity\": 80, \"album_group\":\"album\"",
        );
        let a: Album = serde_json::from_str(&legacy).unwrap();
        assert_eq!(a.label.as_deref(), Some("Columbia"));
        assert_eq!(a.popularity, Some(80));

        let simplified: SimplifiedAlbum = serde_json::from_str(&legacy).unwrap();
        assert_eq!(simplified.album_group.as_deref(), Some("album"));
    }

    #[test]
    fn release_year_extracted_from_date() {
        let a: Album = serde_json::from_str(MODERN_ALBUM).unwrap();
        assert_eq!(a.release_year(), Some("2013"));
    }

    #[test]
    fn release_year_none_when_date_missing_or_short() {
        let a: Album = serde_json::from_str(MODERN_ALBUM).unwrap();
        assert_eq!(
            Album {
                release_date: None,
                ..a
            }
            .release_year(),
            None
        );

        let short: Album =
            serde_json::from_str(&MODERN_ALBUM.replace("\"2013-05-17\"", "\"20\"")).unwrap();
        assert_eq!(short.release_year(), None);
    }

    #[test]
    fn artist_line_joins_names() {
        let a: Album = serde_json::from_str(MODERN_ALBUM).unwrap();
        assert_eq!(a.artist_line(), "Daft Punk");
    }

    #[test]
    fn artwork_for_returns_image() {
        let a: Album = serde_json::from_str(MODERN_ALBUM).unwrap();
        assert!(a.artwork_for(300).is_some());
    }
}
