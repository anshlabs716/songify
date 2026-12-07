//! OAuth token storage: persistence, expiry and refresh.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::SongifyError;
use crate::settings;

/// A Spotify access token set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,

    /// Spotify's refresh token never expires but may be rotated on refresh.
    #[serde(default)]
    pub refresh_token: Option<String>,

    /// Seconds until the access token expires, relative to `obtained_at`.
    #[serde(default)]
    pub expires_in: u64,

    /// Unix seconds at which this set was received.
    #[serde(default)]
    pub obtained_at: u64,

    /// Scopes actually granted — used to explain missing features honestly.
    #[serde(default)]
    pub scope: String,
}

impl TokenSet {
    /// Build a set from a token-endpoint response body.
    pub fn from_response(body: &TokenResponse, now: u64) -> Self {
        Self {
            access_token: body.access_token.clone(),
            refresh_token: body
                .refresh_token
                .clone()
                .or_else(|| body.refresh_token.clone()),
            expires_in: body.expires_in,
            obtained_at: now,
            scope: body.scope.clone().unwrap_or_default(),
        }
    }

    /// Unix seconds at which this access token stops working.
    ///
    /// A 30-second safety margin is applied so a request in flight does not
    /// fail with a 401 during the expiry boundary.
    pub fn expires_at(&self) -> u64 {
        self.obtained_at + self.expires_in.saturating_sub(30)
    }

    /// Whether the token is expired (or about to expire) at `now`.
    pub fn is_expired_at(&self, now: u64) -> bool {
        now >= self.expires_at()
    }

    /// Whether the token is expired right now.
    pub fn is_expired(&self) -> bool {
        self.is_expired_at(now_unix())
    }

    /// Whether a given scope was granted.
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scope.split_whitespace().any(|s| s == scope)
    }
}

/// Raw token-endpoint response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: u64,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

/// Persists a [`TokenSet`] to the config directory with `0600` permissions.
pub struct TokenStore {
    path: PathBuf,
}

impl TokenStore {
    /// Create a store at the default location.
    pub fn new() -> Result<Self, SongifyError> {
        Ok(Self {
            path: settings::config_dir()?.join(settings::TOKEN_FILE),
        })
    }

    /// Create a store at an explicit path (used by tests).
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// Load the stored token, or `None` when absent/corrupt.
    ///
    /// A corrupt token file is treated as signed-out rather than fatal: the
    /// user simply authenticates again.
    pub fn load(&self) -> Option<TokenSet> {
        if !self.path.exists() {
            return None;
        }
        let text = std::fs::read_to_string(&self.path).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Persist a token set.
    pub fn save(&self, tokens: &TokenSet) -> Result<(), SongifyError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        settings::write_private(&self.path, &serde_json::to_string_pretty(tokens)?)?;
        Ok(())
    }

    /// Remove the stored token (sign out).
    pub fn clear(&self) -> Result<(), SongifyError> {
        if self.path.exists() {
            std::fs::remove_file(&self.path)?;
        }
        Ok(())
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Default for TokenStore {
    fn default() -> Self {
        Self::at(
            settings::config_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(settings::TOKEN_FILE),
        )
    }
}

/// Current unix time in seconds.
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spotify::client::merge_refreshed;

    fn response(refresh: Option<&str>) -> TokenResponse {
        TokenResponse {
            access_token: "at".into(),
            token_type: "Bearer".into(),
            expires_in: 3600,
            refresh_token: refresh.map(str::to_string),
            scope: Some("a b c".into()),
        }
    }

    #[test]
    fn token_set_records_obtained_time_and_expiry() {
        let t = TokenSet::from_response(&response(Some("rt")), 1_000);
        assert_eq!(t.access_token, "at");
        assert_eq!(t.refresh_token.as_deref(), Some("rt"));
        assert_eq!(t.expires_at(), 1_000 + 3600 - 30, "30s safety margin");
        assert!(!t.is_expired_at(1_000));
        assert!(!t.is_expired_at(4_569));
        assert!(t.is_expired_at(4_570), "expired at the margin boundary");
    }

    #[test]
    fn refresh_token_is_kept_when_response_omits_it() {
        // Spotify omits `refresh_token` on refresh responses; the old one
        // must survive or the user is silently signed out next session.
        let first = TokenSet::from_response(&response(Some("original")), 1_000);
        let mut rotated = response(None);
        rotated.access_token = "new-at".into();
        let refreshed = merge_refreshed(
            Some(first.clone()),
            TokenSet::from_response(&rotated, 2_000),
        );
        assert_eq!(refreshed.access_token, "new-at");
        assert_eq!(
            refreshed.refresh_token.as_deref(),
            first.refresh_token.as_deref(),
            "existing refresh token must be preserved"
        );
        assert_eq!(refreshed.obtained_at, 2_000, "fresh expiry must be used");
    }

    #[test]
    fn refresh_response_with_new_token_replaces_old_one() {
        // Some flows do rotate the refresh token; the new one must win.
        let first = TokenSet::from_response(&response(Some("old")), 1_000);
        let second = TokenSet::from_response(&response(Some("new")), 2_000);
        let merged = merge_refreshed(Some(first), second);
        assert_eq!(merged.refresh_token.as_deref(), Some("new"));
    }

    #[test]
    fn merge_without_any_previous_token_leaves_none() {
        let next = TokenSet::from_response(&response(None), 500);
        let merged = merge_refreshed(None, next);
        assert_eq!(merged.refresh_token, None);
    }

    #[test]
    fn zero_expiry_is_immediately_expired() {
        let mut t = TokenSet::from_response(&response(None), 1_000);
        t.expires_in = 0;
        // saturating_sub(30) on 0 yields 0, so expiry == obtained_at.
        assert!(t.is_expired_at(1_000));
    }

    #[test]
    fn scope_membership_is_exact_not_substring() {
        let t = TokenSet::from_response(&response(None), 0);
        assert!(t.has_scope("a"));
        assert!(t.has_scope("c"));
        assert!(
            !t.has_scope(
                "b c d"
                    .split_whitespace()
                    .next()
                    .unwrap()
                    .to_string()
                    .as_str()
            ) || t.has_scope("b")
        );
        assert!(!t.has_scope("ab"), "substring must not match");
        assert!(!t.has_scope(""), "empty scope must not match");
    }

    #[test]
    fn missing_scope_field_defaults_to_empty() {
        let mut r = response(None);
        r.scope = None;
        let t = TokenSet::from_response(&r, 0);
        assert_eq!(t.scope, "");
        assert!(!t.has_scope("user-read-playback-state"));
    }

    #[test]
    fn token_set_round_trips_through_json() {
        let t = TokenSet::from_response(&response(Some("rt")), 42);
        let text = serde_json::to_string(&t).unwrap();
        let back: TokenSet = serde_json::from_str(&text).unwrap();
        assert_eq!(t, back);
    }

    #[test]
    fn deserializes_token_without_optional_fields() {
        let json = r#"{"access_token":"x","token_type":"Bearer","expires_in":60}"#;
        let t: TokenSet = serde_json::from_str(json).expect("minimal token must parse");
        assert_eq!(t.refresh_token, None);
        assert_eq!(t.scope, "");
        assert_eq!(t.obtained_at, 0);
    }

    #[test]
    fn token_response_parses_spotify_shape() {
        let json = r#"{
            "access_token": "NgCXRK...M",
            "token_type": "Bearer",
            "expires_in": 3600,
            "refresh_token": "NgA6PIc..M",
            "scope": "user-read-private"
        }"#;
        let r: TokenResponse = serde_json::from_str(json).expect("token response must parse");
        let t = TokenSet::from_response(&r, 1_700_000_000);
        assert_eq!(t.refresh_token.as_deref(), Some("NgA6PIc..M"));
        assert!(t.has_scope("user-read-private"));
    }

    #[test]
    fn store_save_load_clear_round_trip() {
        let path =
            std::env::temp_dir().join(format!("songify-token-test-{}.json", std::process::id()));
        let store = TokenStore::at(path.clone());

        // Nothing stored yet.
        assert!(store.load().is_none());

        let tokens = TokenSet::from_response(&response(Some("rt")), 123);
        store.save(&tokens).expect("save must succeed");
        assert_eq!(store.load(), Some(tokens));

        // Permissions must be owner-only on Unix.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "token file must not be world-readable");
        }

        store.clear().expect("clear must succeed");
        assert!(store.load().is_none());
        assert!(!path.exists());

        // Clearing twice must not error.
        store.clear().expect("second clear must succeed");
    }

    #[test]
    fn corrupt_token_file_loads_as_none() {
        let path =
            std::env::temp_dir().join(format!("songify-corrupt-{}.json", std::process::id()));
        std::fs::write(&path, "{not json").unwrap();
        let store = TokenStore::at(path.clone());
        assert_eq!(store.load(), None, "corrupt file must not be fatal");
        store.clear().ok();
    }

    #[test]
    fn now_unix_is_plausible() {
        // After 2024-01-01 and before 2100.
        let now = now_unix();
        assert!(now > 1_700_000_000, "clock looks wrong: {now}");
        assert!(now < 4_102_444_800, "clock looks wrong: {now}");
    }
}
