//! OAuth 2.0 Authorization Code flow with PKCE (RFC 7636).
//!
//! Spotify requires PKCE for native/loopback clients. There is **no client
//! secret** in Songify — the verifier stays on-device and the token exchange
//! proves possession of it instead.
//!
//! Flow:
//! 1. Generate `code_verifier`, derive `code_challenge` (S256).
//! 2. Open the browser at `accounts.spotify.com/authorize`.
//! 3. Spotify redirects to `http://127.0.0.1:{port}/callback?code=…`.
//! 4. Exchange `code` + `code_verifier` at `api.spotify.com/api/token`.

pub mod pkce;
pub mod server;
pub mod token;

pub use pkce::Pkce;
pub use token::TokenStore;

use crate::error::SongifyError;

/// Scopes Songify requests.
///
/// Chosen to cover exactly the features in the implementation plan — no
/// broader scope is requested than the app actually uses.
pub const SCOPES: &[&str] = &[
    // Profile
    "user-read-private",
    // Playback / Connect
    "user-read-playback-state",
    "user-modify-playback-state",
    "user-read-currently-playing",
    // Home: recently played, top items
    "user-read-recently-played",
    "user-top-read",
    // Library
    "user-library-read",
    "user-library-modify",
    // Playlists (read + create, public and private)
    "playlist-read-private",
    "playlist-read-collaborative",
    "playlist-modify-public",
    "playlist-modify-private",
    // Followed artists
    "user-follow-read",
];

/// The space-delimited scope string sent to Spotify.
pub fn scope_string() -> String {
    SCOPES.join(" ")
}

/// Build the browser authorization URL.
pub fn authorize_url(client_id: &str, redirect_uri: &str, pkce: &Pkce) -> String {
    format!(
        "https://accounts.spotify.com/authorize\
         ?client_id={client_id}\
         &response_type=code\
         &redirect_uri={redirect}\
         &code_challenge_method=S256\
         &code_challenge={challenge}\
         &scope={scope}",
        client_id = urlencode(client_id),
        redirect = urlencode(redirect_uri),
        challenge = urlencode(&pkce.challenge),
        scope = urlencode(&scope_string()),
    )
}

/// Minimal percent-encoding for query parameters.
///
/// Uses `url`'s serializer semantics for the characters Spotify's endpoints
/// actually need; deliberately conservative so it never over-encodes.
pub fn urlencode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Parse a query string into key/value pairs.
pub fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(k), percent_decode(v))
        })
        .collect()
}

/// Decode percent-encoded bytes, plus-decoded to space.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = &input[i + 1..i + 3];
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Extract a single parameter from a query string.
pub fn query_param(query: &str, key: &str) -> Option<String> {
    parse_query(query)
        .into_iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

/// Map Spotify's token-endpoint error codes onto domain errors.
pub fn map_token_error(error: &str) -> SongifyError {
    match error {
        "invalid_grant" | "expired_token" => SongifyError::TokenExpired,
        "invalid_client" | "unauthorized_client" => {
            SongifyError::AccessDenied("client id is not valid or not allowlisted".into())
        }
        "insufficient_client_scope" | "invalid_scope" => {
            SongifyError::AccessDenied("the requested scopes were not granted".into())
        }
        _ => SongifyError::AuthRequired,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_cover_every_plan_feature() {
        let joined = SCOPES.join(" ");
        for required in [
            "user-read-playback-state",
            "user-modify-playback-state",
            "user-read-recently-played",
            "user-top-read",
            "user-library-read",
            "playlist-modify-private",
            "playlist-modify-public",
            "user-follow-read",
        ] {
            assert!(joined.contains(required), "missing scope {required}");
        }
        // No scope beyond the documented set (no user-read-email, no webhooks).
        assert_eq!(SCOPES.len(), 13);
    }

    #[test]
    fn scope_string_is_space_separated() {
        assert_eq!(scope_string().matches(' ').count(), SCOPES.len() - 1);
    }

    #[test]
    fn urlencode_leaves_unreserved_chars_alone() {
        assert_eq!(urlencode("abc-XYZ_0.9~"), "abc-XYZ_0.9~");
        assert_eq!(urlencode("a b"), "a+b");
        assert_eq!(urlencode("a&b=c"), "a%26b%3Dc");
        assert_eq!(urlencode("é"), "%C3%A9");
    }

    #[test]
    fn authorize_url_contains_required_parameters() {
        let pkce = Pkce::generate();
        let url = authorize_url("cid123", "http://127.0.0.1:8989/callback", &pkce);
        assert!(url.starts_with("https://accounts.spotify.com/authorize"));
        assert!(url.contains("client_id=cid123"));
        assert!(url.contains("response_type=code"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains(&format!("code_challenge={}", pkce.challenge)));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A8989%2Fcallback"));
        assert!(url.contains("scope="));
    }

    #[test]
    fn parse_query_handles_multiple_pairs() {
        let q = "code=abc&state=xyz&error=";
        assert_eq!(query_param(q, "code").as_deref(), Some("abc"));
        assert_eq!(query_param(q, "state").as_deref(), Some("xyz"));
        assert_eq!(query_param(q, "missing"), None);
    }

    #[test]
    fn parse_query_decodes_percent_escapes() {
        assert_eq!(
            query_param("error=access_denied", "error").unwrap(),
            "access_denied"
        );
        assert_eq!(query_param("code=a%2Bb", "code").unwrap(), "a+b");
        assert_eq!(query_param("code=a+b", "code").unwrap(), "a b");
    }

    #[test]
    fn query_param_handles_missing_value() {
        assert_eq!(query_param("flag", "flag").as_deref(), Some(""));
        assert_eq!(query_param("", "x"), None);
    }

    #[test]
    fn percent_decode_tolerates_bad_escapes() {
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("%41"), "A");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn token_errors_map_to_domain_errors() {
        assert!(matches!(
            map_token_error("invalid_grant"),
            SongifyError::TokenExpired
        ));
        assert!(matches!(
            map_token_error("invalid_client"),
            SongifyError::AccessDenied(_)
        ));
        assert!(matches!(
            map_token_error("something_new"),
            SongifyError::AuthRequired
        ));
        assert!(map_token_error("invalid_grant").requires_reauth());
    }
}
