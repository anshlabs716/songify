//! HTTP client for the Spotify Web API.
//!
//! Responsibilities:
//! * attach and refresh bearer tokens,
//! * map HTTP status codes onto [`SongifyError`],
//! * honour Spotify's `Retry-After` on 429,
//! * treat `429 QUOTA_EXCEEDED` (Development Mode) as a normal condition.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::auth::token::{now_unix, TokenResponse, TokenSet};
use crate::error::{error_from_status, SongifyError};

/// Base URL for the Web API.
pub const API_BASE: &str = "https://api.spotify.com/v1";
/// Token endpoint.
pub const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";

/// Shared handle to the API client.
pub type SharedClient = Arc<SpotifyClient>;

/// A Spotify Web API client.
pub struct SpotifyClient {
    http: reqwest::Client,
    tokens: parking_lot::RwLock<Option<TokenSet>>,
    client_id: String,
}

impl SpotifyClient {
    /// Build a client with an initial token set (may be `None` when signed out).
    pub fn new(client_id: String, tokens: Option<TokenSet>) -> Result<Self, SongifyError> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("songify/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            http,
            tokens: parking_lot::RwLock::new(tokens),
            client_id,
        })
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// Replace the stored token set (after a login or refresh).
    pub fn set_tokens(&self, tokens: Option<TokenSet>) {
        *self.tokens.write() = tokens;
    }

    pub fn tokens(&self) -> Option<TokenSet> {
        self.tokens.read().clone()
    }

    /// Whether a valid, unexpired token is held.
    pub fn is_authenticated(&self) -> bool {
        self.tokens
            .read()
            .as_ref()
            .is_some_and(|t| !t.is_expired() && !t.access_token.is_empty())
    }

    /// Force a token refresh (used after a 401).
    async fn refresh(&self) -> Result<(), SongifyError> {
        let refresh_token = self
            .tokens
            .read()
            .as_ref()
            .and_then(|t| t.refresh_token.clone())
            .ok_or(SongifyError::TokenExpired)?;

        let params = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.as_str()),
            ("client_id", self.client_id.as_str()),
        ];

        let response = self
            .http
            .post(TOKEN_URL)
            .form(&params)
            .send()
            .await
            .map_err(SongifyError::Network)?;

        let status = response.status().as_u16();
        let text = response.text().await.map_err(SongifyError::Network)?;

        if !(200..300).contains(&status) {
            let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let err = parsed.get("error").and_then(|e| e.as_str()).unwrap_or("");
            if err == "invalid_grant" {
                // Refresh token revoked or expired: the user must sign in again.
                self.set_tokens(None);
                return Err(SongifyError::TokenExpired);
            }
            return Err(crate::auth::map_token_error(err));
        }

        let body: TokenResponse = serde_json::from_str(&text)?;
        let existing = self.tokens.read().clone();
        let next = merge_refreshed(existing, TokenSet::from_response(&body, now_unix()));
        self.set_tokens(Some(next));
        Ok(())
    }

    /// A currently-valid access token, refreshing if needed.
    async fn bearer(&self) -> Result<String, SongifyError> {
        let current = self
            .tokens
            .read()
            .clone()
            .ok_or(SongifyError::AuthRequired)?;
        if !current.is_expired() {
            return Ok(current.access_token);
        }
        self.refresh().await?;
        self.tokens
            .read()
            .clone()
            .map(|t| t.access_token)
            .ok_or(SongifyError::TokenExpired)
    }

    /// Perform a request and decode the JSON body.
    pub async fn request<B, R>(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&B>,
    ) -> Result<R, SongifyError>
    where
        B: Serialize + ?Sized,
        R: DeserializeOwned,
    {
        let text = self.request_raw(method, path, query, body).await?;
        if text.is_empty() {
            // 204 No Content and empty bodies decode to a unit-ish default.
            return serde_json::from_str("null").map_err(|_| {
                SongifyError::InvalidResponse("expected JSON but got an empty body".into())
            });
        }
        serde_json::from_str(&text).map_err(|e| SongifyError::InvalidResponse(e.to_string()))
    }

    /// Perform a request and return the raw body text.
    ///
    /// Retries once after refreshing the token on a 401, and waits out a
    /// `Retry-After` on a 429 when the delay is short enough to be usable.
    pub async fn request_raw<B>(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&B>,
    ) -> Result<String, SongifyError>
    where
        B: Serialize + ?Sized,
    {
        let url = if path.starts_with("http") {
            path.to_string()
        } else {
            format!("{API_BASE}{path}")
        };

        let mut retried = false;
        loop {
            let token = self.bearer().await?;
            let mut req = self
                .http
                .request(method.clone(), &url)
                .bearer_auth(token)
                .query(query);

            if let Some(b) = body {
                req = req.json(b);
            }

            let response = req.send().await.map_err(SongifyError::Network)?;
            let status = response.status();

            if status.as_u16() == 401 && !retried {
                // Token expired server-side before we noticed; refresh once.
                retried = true;
                self.refresh().await?;
                continue;
            }

            if status.as_u16() == 429 {
                let retry_after = response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0);

                let text = response.text().await.unwrap_or_default();
                if text.contains("QUOTA_EXCEEDED") {
                    // Development Mode quota bucket exhausted — expected.
                    return Err(SongifyError::QuotaExceeded);
                }
                if retry_after > 0 && retry_after <= 5 {
                    // Short, bounded wait; longer waits surface to the UI.
                    tokio::time::sleep(Duration::from_secs(retry_after)).await;
                    if !retried {
                        retried = true;
                        continue;
                    }
                }
                return Err(SongifyError::RateLimited {
                    retry_after_seconds: retry_after,
                });
            }

            if status.as_u16() == 204 {
                return Ok(String::new());
            }

            let text = response.text().await.unwrap_or_default();

            if !status.is_success() {
                return Err(map_api_error(status.as_u16(), &text));
            }
            return Ok(text);
        }
    }

    /// GET helper.
    pub async fn get<R: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<R, SongifyError> {
        self.request(reqwest::Method::GET, path, query, None::<&()>)
            .await
    }

    /// POST helper.
    pub async fn post<B: Serialize + ?Sized, R: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: Option<&B>,
    ) -> Result<R, SongifyError> {
        self.request(reqwest::Method::POST, path, query, body).await
    }

    /// PUT helper.
    pub async fn put<B: Serialize + ?Sized, R: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: Option<&B>,
    ) -> Result<R, SongifyError> {
        self.request(reqwest::Method::PUT, path, query, body).await
    }

    /// DELETE helper.
    pub async fn delete<B: Serialize + ?Sized, R: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: Option<&B>,
    ) -> Result<R, SongifyError> {
        self.request(reqwest::Method::DELETE, path, query, body)
            .await
    }

    /// PUT helper that discards the response body.
    ///
    /// Spotify returns 204 with no body for most control endpoints; a generic
    /// `put::<_, ()>` would still try to decode, so this short-circuits.
    pub async fn put_unit<B: Serialize + ?Sized>(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: Option<&B>,
    ) -> Result<(), SongifyError> {
        self.request_raw(reqwest::Method::PUT, path, query, body)
            .await?;
        Ok(())
    }

    /// POST helper that discards the response body.
    pub async fn post_unit<B: Serialize + ?Sized>(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: Option<&B>,
    ) -> Result<(), SongifyError> {
        self.request_raw(reqwest::Method::POST, path, query, body)
            .await?;
        Ok(())
    }

    /// DELETE helper that discards the response body.
    pub async fn delete_unit<B: Serialize + ?Sized>(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: Option<&B>,
    ) -> Result<(), SongifyError> {
        self.request_raw(reqwest::Method::DELETE, path, query, body)
            .await?;
        Ok(())
    }

    /// Whether the access token carries a scope required for a feature.
    pub fn has_scope(&self, scope: &str) -> bool {
        self.tokens
            .read()
            .as_ref()
            .is_some_and(|t| t.has_scope(scope))
    }
}

/// Merge a refresh response into the previous token set.
///
/// Spotify **omits** `refresh_token` on refresh responses (it only issues one
/// on the initial authorization-code exchange). Dropping the old value would
/// silently sign the user out on the next refresh, so the previous token is
/// carried forward whenever the response provides no new one.
///
/// Kept as a free function so the behaviour is unit-testable without a
/// network round-trip.
pub fn merge_refreshed(existing: Option<TokenSet>, mut next: TokenSet) -> TokenSet {
    if next.refresh_token.is_none() {
        next.refresh_token = existing.and_then(|t| t.refresh_token);
    }
    next
}

/// Map an error response body onto a domain error.
pub fn map_api_error(status: u16, body: &str) -> SongifyError {
    let parsed: serde_json::Value = serde_json::from_str(body).unwrap_or_default();

    // Spotify's error envelope: {"error": {"status": 404, "message": "..."}}
    let raw = parsed
        .get("error")
        .and_then(|e| {
            if e.is_object() {
                e.get("message")
                    .and_then(|m| m.as_str())
                    .map(str::to_string)
            } else {
                e.as_str().map(str::to_string)
            }
        })
        .or_else(|| {
            parsed
                .get("error_description")
                .and_then(|d| d.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            if body.is_empty() {
                format!("HTTP {status}")
            } else {
                body.to_string()
            }
        });

    // Truncate uniformly: error bodies can be arbitrarily long (HTML gateways,
    // huge JSON blobs) and this string ends up in a toast.
    let message = truncate_chars(&raw, 200);

    // Development Mode allowlist rejection.
    if status == 403 && message.to_lowercase().contains("allowlist") {
        return SongifyError::AccessDenied(
            "this Spotify account is not on the app's Development Mode allowlist".into(),
        );
    }

    if status == 429 && message.contains("QUOTA_EXCEEDED") {
        return SongifyError::QuotaExceeded;
    }

    error_from_status(status, message)
}

/// Truncate to at most `max` characters, appending an ellipsis when cut.
fn truncate_chars(input: &str, max: usize) -> String {
    if input.chars().count() <= max {
        return input.to_string();
    }
    let mut out: String = input.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Seconds until a token expires, for scheduling proactive refresh.
pub fn seconds_until_expiry(tokens: &TokenSet) -> i64 {
    let now = now_unix() as i64;
    tokens.expires_at() as i64 - now
}

/// Current unix time, exposed for callers scheduling refreshes.
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_base_is_https_and_versioned() {
        assert!(API_BASE.starts_with("https://"));
        assert!(API_BASE.ends_with("/v1"));
        assert!(TOKEN_URL.starts_with("https://"));
    }

    #[test]
    fn error_envelope_is_decoded() {
        let body = r#"{"error":{"status":404,"message":"Invalid track Id"}}"#;
        let e = map_api_error(404, body);
        match e {
            SongifyError::Api { status, message } => {
                assert_eq!(status, 404);
                assert_eq!(message, "Invalid track Id");
            }
            other => panic!("expected Api error, got {other:?}"),
        }
    }

    #[test]
    fn simple_string_error_envelope_is_decoded() {
        // Some endpoints return {"error":"invalid"} instead of an object.
        let e = map_api_error(400, r#"{"error":"invalid"}"#);
        assert!(matches!(e, SongifyError::Api { status: 400, .. }));
    }

    #[test]
    fn quota_exceeded_maps_to_quota_error() {
        let body = r#"{"error":{"status":429,"message":"QUOTA_EXCEEDED"}}"#;
        assert!(matches!(
            map_api_error(429, body),
            SongifyError::QuotaExceeded
        ));
    }

    #[test]
    fn plain_429_maps_to_rate_limit() {
        let body = r#"{"error":{"status":429,"message":"Slow down"}}"#;
        assert!(matches!(
            map_api_error(429, body),
            SongifyError::RateLimited { .. }
        ));
    }

    #[test]
    fn allowlist_rejection_maps_to_access_denied() {
        let body = r#"{"error":{"status":403,"message":"User not in allowlist"}}"#;
        let e = map_api_error(403, body);
        assert!(matches!(e, SongifyError::AccessDenied(_)));
        assert!(e.requires_reauth());
    }

    #[test]
    fn other_403_still_maps_to_access_denied() {
        let body = r#"{"error":{"status":403,"message":"Insufficient client scope"}}"#;
        assert!(matches!(
            map_api_error(403, body),
            SongifyError::AccessDenied(_)
        ));
    }

    #[test]
    fn unauthorized_maps_to_unauthorized() {
        let body = r#"{"error":{"status":401,"message":"The access token expired"}}"#;
        assert!(matches!(
            map_api_error(401, body),
            SongifyError::Unauthorized
        ));
    }

    #[test]
    fn malformed_body_falls_back_to_status_text() {
        let e = map_api_error(500, "<html>gateway error</html>");
        match e {
            SongifyError::Api { status, message } => {
                assert_eq!(status, 500);
                assert!(message.contains("gateway error"));
            }
            other => panic!("expected Api error, got {other:?}"),
        }
    }

    #[test]
    fn empty_body_reports_http_status() {
        let e = map_api_error(502, "");
        match e {
            SongifyError::Api { status, message } => {
                assert_eq!(status, 502);
                assert_eq!(message, "HTTP 502");
            }
            other => panic!("expected Api error, got {other:?}"),
        }
    }

    #[test]
    fn long_error_bodies_are_truncated() {
        let long = "x".repeat(1000);
        let body = format!(r#"{{"error":{{"status":500,"message":"{long}"}}}}"#);
        let e = map_api_error(500, &body);
        if let SongifyError::Api { message, .. } = e {
            assert!(
                message.chars().count() <= 200,
                "message should be truncated to 200 chars, got {}",
                message.chars().count()
            );
            assert!(message.ends_with('…'), "truncation should be visible");
        } else {
            panic!("expected Api error");
        }
    }

    #[test]
    fn truncate_chars_handles_multibyte_text() {
        // A 200-char cap must not panic or split a code point.
        let long = "é".repeat(500);
        let out = truncate_chars(&long, 200);
        assert_eq!(out.chars().count(), 200);
        assert!(out.ends_with('…'));

        let short = "ok".to_string();
        assert_eq!(truncate_chars(&short, 200), "ok");
    }

    #[test]
    fn seconds_until_expiry_is_signed_and_relative() {
        let mut t = TokenSet::from_response(
            &crate::auth::token::TokenResponse {
                access_token: "x".into(),
                token_type: "Bearer".into(),
                expires_in: 3600,
                refresh_token: None,
                scope: None,
            },
            crate::auth::token::now_unix(),
        );
        let future = seconds_until_expiry(&t);
        assert!(future > 3000 && future <= 3600, "got {future}");

        // Expired token yields a negative countdown.
        t.obtained_at = 0;
        assert!(seconds_until_expiry(&t) < 0);
    }

    #[test]
    fn unix_now_matches_system_clock() {
        let a = unix_now();
        let b = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!((a as i64 - b as i64).abs() <= 2);
    }
}
