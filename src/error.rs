//! Unified error type for Songify.
//!
//! Every fallible operation in the crate maps into [`SongifyError`] so that the
//! UI layer has exactly one error shape to render. Errors are deliberately
//! structured: the UI needs to distinguish "retry me" from "log in again" from
//! "this is permanently unavailable", because those produce different UI
//! treatments (spinner / re-auth prompt / disabled control).

use std::fmt;

/// Top-level error type.
#[derive(Debug, thiserror::Error)]
pub enum SongifyError {
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),

    /// Transport failure from `ureq`, the synchronous client used for the
    /// OAuth token exchange and artwork downloads (both run off the tokio
    /// runtime, where `reqwest`'s async client cannot be used).
    #[error("network error: {0}")]
    Transport(String),

    #[error("spotify api error ({status}): {message}")]
    Api { status: u16, message: String },

    /// Spotify's Development Mode quota buckets were exhausted.
    ///
    /// This is a *normal, expected* condition for a Development Mode app and
    /// must be surfaced as "try again shortly", never as a fatal error.
    #[error("spotify quota exceeded — try again shortly")]
    QuotaExceeded,

    #[error("rate limited — retry after {retry_after_seconds}s")]
    RateLimited { retry_after_seconds: u64 },

    #[error("authentication required")]
    AuthRequired,

    #[error("access token expired and could not be refreshed")]
    TokenExpired,

    /// The user's Spotify token was revoked, or they are not on the
    /// Development Mode allowlist (Spotify returns 403 for non-allowlisted users).
    #[error("access denied: {0}")]
    AccessDenied(String),

    #[error("spotify returned an unauthenticated response")]
    Unauthorized,

    #[error("offline or no network connection")]
    Offline,

    #[error("invalid or malformed response from spotify: {0}")]
    InvalidResponse(String),

    #[error("missing required field in response: {0}")]
    MissingField(String),

    #[error("operation not supported by the spotify web api: {0}")]
    Unsupported(&'static str),

    #[error("local files cannot be added to a playlist")]
    LocalFileNotPlaylistable,

    #[error("configuration error: {0}")]
    Config(String),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("image decoding failed: {0}")]
    Image(String),
}

impl SongifyError {
    /// Whether the caller should retry the same request after a delay.
    ///
    /// Quota, rate limits and transient network failures are retryable;
    /// auth and unsupported-operation errors are not.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            Self::QuotaExceeded
                | Self::RateLimited { .. }
                | Self::Network(_)
                | Self::Transport(_)
                | Self::Offline
        )
    }

    /// Whether the user must re-authenticate to proceed.
    pub fn requires_reauth(&self) -> bool {
        matches!(
            self,
            Self::AuthRequired | Self::TokenExpired | Self::Unauthorized | Self::AccessDenied(_)
        )
    }

    /// Whether the failure means "Spotify does not support this at all",
    /// which the UI renders as a permanently disabled control rather than
    /// an error toast.
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported(_))
    }

    /// The HTTP status code, when the error came from an API response.
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Api { status, .. } => Some(*status),
            Self::Unauthorized => Some(401),
            Self::AccessDenied(_) => Some(403),
            Self::QuotaExceeded => Some(429),
            Self::RateLimited { .. } => Some(429),
            _ => None,
        }
    }
}

/// Map an HTTP status code onto the appropriate domain error.
///
/// Kept separate so the API client stays declarative about status handling and
/// the mapping can be unit-tested in isolation.
pub fn error_from_status(status: u16, message: impl Into<String>) -> SongifyError {
    let message = message.into();
    match status {
        401 => SongifyError::Unauthorized,
        403 => SongifyError::AccessDenied(message),
        429 => {
            // Development Mode quota exhaustion and plain rate limiting both
            // surface as 429; distinguish them by message when possible.
            if message.contains("QUOTA_EXCEEDED") {
                SongifyError::QuotaExceeded
            } else {
                SongifyError::RateLimited {
                    retry_after_seconds: 0,
                }
            }
        }
        _ => SongifyError::Api { status, message },
    }
}

impl fmt::Display for crate::models::QueueCapability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Supported => write!(f, "Supported"),
            Self::Unavailable { reason } => write!(f, "Unavailable: {reason}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_is_retryable_and_not_reauth() {
        let e = SongifyError::QuotaExceeded;
        assert!(e.is_retryable());
        assert!(!e.requires_reauth());
        assert_eq!(e.status(), Some(429));
    }

    #[test]
    fn quota_exceeded_detected_by_message() {
        let e = error_from_status(429, r#"{"reason":"QUOTA_EXCEEDED"}"#);
        assert!(matches!(e, SongifyError::QuotaExceeded));
    }

    #[test]
    fn plain_429_is_rate_limit_not_quota() {
        let e = error_from_status(429, "slow down");
        assert!(matches!(e, SongifyError::RateLimited { .. }));
    }

    #[test]
    fn forbidden_maps_to_access_denied() {
        let e = error_from_status(403, "user not allowlisted");
        assert!(matches!(e, SongifyError::AccessDenied(_)));
        assert!(e.requires_reauth());
        assert_eq!(e.status(), Some(403));
    }

    #[test]
    fn unauthorized_maps_to_unauthorized() {
        let e = error_from_status(401, "expired");
        assert!(matches!(e, SongifyError::Unauthorized));
        assert!(e.requires_reauth());
    }

    #[test]
    fn unsupported_is_not_retryable() {
        let e = SongifyError::Unsupported("clear playback queue");
        assert!(e.is_unsupported());
        assert!(!e.is_retryable());
        assert!(!e.requires_reauth());
    }

    #[test]
    fn server_errors_are_api_errors() {
        let e = error_from_status(500, "boom");
        assert!(matches!(e, SongifyError::Api { status: 500, .. }));
        assert!(!e.is_retryable());
    }
}
