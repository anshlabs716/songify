//! Show (podcast) model.

use serde::{Deserialize, Serialize};

use super::images::Image;
use super::{SpotifyId, SpotifyUri};

/// A podcast show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Show {
    pub id: SpotifyId,
    pub name: String,
    pub uri: SpotifyUri,

    #[serde(default)]
    pub description: Option<String>,

    #[serde(default)]
    pub publisher: Option<String>,

    #[serde(default)]
    pub images: Vec<Image>,

    #[serde(default)]
    pub total_episodes: Option<u32>,

    #[serde(default)]
    pub explicit: bool,

    #[serde(default)]
    pub external_urls: std::collections::HashMap<String, String>,
}

/// A show saved in the user's library, from `GET /me/shows`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedShow {
    #[serde(default)]
    pub added_at: Option<String>,

    pub show: Show,
}

impl Show {
    pub fn artwork_for(&self, min_px: u32) -> Option<&Image> {
        Image::best_for(&self.images, min_px)
    }

    pub fn episode_count_label(&self) -> Option<String> {
        self.total_episodes
            .map(|n| format!("{n} episode{}", if n == 1 { "" } else { "s" }))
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

    const SHOW: &str = r#"{
        "id": "4rOjJ6xqbH5Rz",
        "name": "The Rustaceans",
        "uri": "spotify:show:4rOjJ6xqbH5Rz",
        "description": "Conversations about systems\nprogramming",
        "publisher": "Independent",
        "images": [{"url":"https://i.scdn.co/image/s","width":640,"height":640}],
        "total_episodes": 42,
        "explicit": false
    }"#;

    #[test]
    fn parses_show() {
        let s: Show = serde_json::from_str(SHOW).expect("show must parse");
        assert_eq!(s.episode_count_label().as_deref(), Some("42 episodes"));
        assert!(s.artwork_for(300).is_some());
        assert_eq!(s.publisher.as_deref(), Some("Independent"));
    }

    #[test]
    fn parses_minimal_show() {
        let s: Show = serde_json::from_str(r#"{"id":"x","name":"N","uri":"spotify:show:x"}"#)
            .expect("minimal show must parse");
        assert_eq!(s.episode_count_label(), None);
        assert_eq!(s.artwork_for(300), None);
        assert_eq!(s.summary(100), None);
    }

    #[test]
    fn singular_episode_label() {
        let s: Show =
            serde_json::from_str(&SHOW.replace("\"total_episodes\": 42", "\"total_episodes\": 1"))
                .unwrap();
        assert_eq!(s.episode_count_label().as_deref(), Some("1 episode"));
    }

    #[test]
    fn summary_strips_newlines_and_truncates() {
        let s: Show = serde_json::from_str(SHOW).unwrap();
        let text = s.summary(10).unwrap();
        assert!(!text.contains('\n'));
        assert!(text.chars().count() <= 10);
        assert!(text.ends_with('…'));
    }

    #[test]
    fn saved_show_parses() {
        let json = r#"{"added_at":"2024-01-01T00:00:00Z","show":{"id":"x","name":"N","uri":"spotify:show:x"}}"#;
        let s: SavedShow = serde_json::from_str(json).unwrap();
        assert_eq!(s.added_at.as_deref(), Some("2024-01-01T00:00:00Z"));
        assert_eq!(s.show.name, "N");
    }

    #[test]
    fn saved_show_parses_without_added_at() {
        let json = r#"{"show":{"id":"x","name":"N","uri":"spotify:show:x"}}"#;
        let s: SavedShow = serde_json::from_str(json).unwrap();
        assert_eq!(s.added_at, None);
    }
}
