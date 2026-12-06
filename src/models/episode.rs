//! Episode (podcast) model.
//!
//! Episodes appear in queues, saved-episode lists and show details. The
//! February 2026 changes did not remove episode fields, but several are
//! optional in practice, so they stay `Option`.

use serde::{Deserialize, Serialize};

use super::images::Image;
use super::track::format_millis;
use super::{SpotifyId, SpotifyUri};

/// A podcast episode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Episode {
    pub id: SpotifyId,
    pub name: String,
    pub uri: SpotifyUri,

    #[serde(default)]
    pub description: Option<String>,

    /// Duration in milliseconds (required by the API, defaulted for safety).
    #[serde(default)]
    pub duration_ms: u64,

    #[serde(default)]
    pub explicit: bool,

    /// Publication date, `YYYY-MM-DD` when precision is `day`.
    #[serde(default)]
    pub release_date: Option<String>,

    #[serde(default)]
    pub release_date_precision: Option<String>,

    #[serde(default)]
    pub images: Vec<Image>,

    #[serde(default)]
    pub show: Option<SimplifiedShow>,

    #[serde(default)]
    pub external_urls: std::collections::HashMap<String, String>,
}

/// Reduced show as embedded in an episode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimplifiedShow {
    pub id: SpotifyId,
    pub name: String,
    pub uri: SpotifyUri,

    #[serde(default)]
    pub publisher: Option<String>,
}

impl Episode {
    pub fn artwork_url(&self) -> Option<&str> {
        Image::largest(&self.images).map(|i| i.url.as_str())
    }

    pub fn show_name(&self) -> String {
        self.show
            .as_ref()
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Unknown show".to_string())
    }

    pub fn duration_display(&self) -> String {
        format_millis(self.duration_ms)
    }

    /// Plain-text description, truncated for list views.
    pub fn summary(&self, max_chars: usize) -> Option<String> {
        let text = self
            .description
            .as_deref()?
            .replace('\n', " ")
            .trim()
            .to_string();
        if text.chars().count() <= max_chars {
            return Some(text);
        }
        let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPISODE_JSON: &str = r#"{
        "id": "512ojhOuo1ktJprKbVcKyQ",
        "name": "Episode One",
        "uri": "spotify:episode:512ojhOuo1ktJprKbVcKyQ",
        "description": "A long description\nacross lines",
        "duration_ms": 1800000,
        "explicit": false,
        "release_date": "2024-04-01",
        "release_date_precision": "day",
        "images": [{"url":"https://i.scdn.co/image/z","width":640,"height":640}],
        "show": {"id":"s1","name":"The Show","uri":"spotify:show:s1","publisher":"Pub"}
    }"#;

    #[test]
    fn parses_episode() {
        let e: Episode = serde_json::from_str(EPISODE_JSON).expect("episode must parse");
        assert_eq!(e.name, "Episode One");
        assert_eq!(e.duration_display(), "30:00");
        assert_eq!(e.show_name(), "The Show");
        assert!(e.artwork_url().is_some());
    }

    #[test]
    fn parses_episode_without_optional_fields() {
        // Minimal payload: only required identity fields.
        let json = r#"{"id":"x","name":"N","uri":"spotify:episode:x"}"#;
        let e: Episode = serde_json::from_str(json).expect("minimal episode must parse");
        assert_eq!(e.duration_ms, 0);
        assert_eq!(e.show_name(), "Unknown show");
        assert_eq!(e.artwork_url(), None);
        assert_eq!(e.duration_display(), "0:00");
    }

    #[test]
    fn summary_strips_newlines_and_truncates() {
        let e: Episode = serde_json::from_str(EPISODE_JSON).unwrap();
        let s = e.summary(10).unwrap();
        assert!(!s.contains('\n'));
        assert!(s.chars().count() <= 10);
        assert!(s.ends_with('…'));
    }

    #[test]
    fn summary_none_when_description_absent() {
        let json = r#"{"id":"x","name":"N","uri":"spotify:episode:x"}"#;
        let e: Episode = serde_json::from_str(json).unwrap();
        assert_eq!(e.summary(100), None);
    }

    #[test]
    fn summary_untruncated_when_short() {
        let e: Episode = serde_json::from_str(EPISODE_JSON).unwrap();
        let s = e.summary(1000).unwrap();
        assert!(s.starts_with("A long description"));
        assert!(!s.ends_with('…'));
    }
}
