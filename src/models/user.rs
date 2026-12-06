//! User profile model.

use serde::{Deserialize, Serialize};

use super::images::Image;
use super::{SpotifyId, SpotifyUri};

/// The current user's profile from `GET /me`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: SpotifyId,
    pub uri: SpotifyUri,

    /// Display name may be unset on new accounts.
    #[serde(default)]
    pub display_name: Option<String>,

    #[serde(default)]
    pub email: Option<String>,

    #[serde(default)]
    pub country: Option<String>,

    #[serde(default)]
    pub product: Option<String>,

    #[serde(default)]
    pub images: Vec<Image>,

    #[serde(default)]
    pub external_urls: std::collections::HashMap<String, String>,
}

impl UserProfile {
    /// Name to show in the UI, falling back to the id when unset.
    pub fn display_or_id(&self) -> &str {
        self.display_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.id)
    }

    /// Avatar URL, if the user has one.
    pub fn avatar_url(&self) -> Option<&str> {
        Image::largest(&self.images).map(|i| i.url.as_str())
    }

    /// Subscription tier (`free`, `premium`, …). Used to explain Premium-only
    /// playback features rather than failing silently.
    pub fn is_premium(&self) -> bool {
        self.product.as_deref() == Some("premium")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_PROFILE: &str = r#"{
        "id": "wizzler",
        "uri": "spotify:user:wizzler",
        "display_name": "Wizzler",
        "email": "wizzler@example.com",
        "country": "SE",
        "product": "premium",
        "images": [{"url":"https://i.scdn.co/image/a","width":320,"height":320}],
        "external_urls": {"spotify":"https://open.spotify.com/user/wizzler"}
    }"#;

    #[test]
    fn parses_full_profile() {
        let u: UserProfile = serde_json::from_str(FULL_PROFILE).expect("profile must parse");
        assert_eq!(u.display_or_id(), "Wizzler");
        assert!(u.is_premium());
        assert!(u.avatar_url().is_some());
    }

    #[test]
    fn display_name_absent_falls_back_to_id() {
        let json = r#"{"id":"nouser","uri":"spotify:user:nouser","product":"free"}"#;
        let u: UserProfile = serde_json::from_str(json).expect("minimal profile must parse");
        assert_eq!(u.display_or_id(), "nouser");
        assert!(!u.is_premium());
        assert_eq!(u.avatar_url(), None);
        assert_eq!(u.email, None);
        assert_eq!(u.country, None);
    }

    #[test]
    fn empty_display_name_falls_back_to_id() {
        let json = r#"{"id":"abc","uri":"spotify:user:abc","display_name":""}"#;
        let u: UserProfile = serde_json::from_str(json).unwrap();
        assert_eq!(u.display_or_id(), "abc");
    }

    #[test]
    fn non_premium_product_detected() {
        let json = FULL_PROFILE.replace("\"premium\"", "\"free\"");
        let u: UserProfile = serde_json::from_str(&json).unwrap();
        assert!(!u.is_premium());
    }
}
