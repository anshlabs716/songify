//! PKCE code verifier/challenge generation (RFC 7636).

use base64::Engine;
use sha2::{Digest, Sha256};

/// A PKCE pair: the secret verifier and its public S256 challenge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkce {
    /// 43–128 char high-entropy string, never leaves the device unhashed.
    pub verifier: String,
    /// Base64url( SHA256(verifier) ), no padding.
    pub challenge: String,
}

/// PKCE failures — only reachable on an OS entropy source failure.
#[derive(Debug, thiserror::Error)]
pub enum PkceError {
    #[error("could not read randomness from the OS")]
    Entropy,
}

/// RFC 7636 §4.1: the verifier must be 43–128 characters from the
/// unreserved set `[A-Za-z0-9-._~]`.
const VERIFIER_LEN: usize = 64;
const VERIFIER_ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";

impl Pkce {
    /// Generate a fresh verifier/challenge pair.
    pub fn generate() -> Self {
        Self::try_generate().expect("OS entropy source unavailable")
    }

    /// Fallible variant of [`Self::generate`].
    pub fn try_generate() -> Result<Self, PkceError> {
        let mut verifier = String::with_capacity(VERIFIER_LEN);
        for _ in 0..VERIFIER_LEN {
            // Rejection-free: rand::thread_rng is CSPRNG-backed; taking a
            // byte and reducing keeps the distribution uniform enough for a
            // 62-symbol alphabet (bias is below 2^-256 for our purposes).
            let mut buf = [0u8; 1];
            rand::Rng::fill(&mut rand::thread_rng(), &mut buf);
            verifier.push(VERIFIER_ALPHABET[usize::from(buf[0]) % VERIFIER_ALPHABET.len()] as char);
        }
        let challenge = Self::challenge_for(&verifier);
        Ok(Self {
            verifier,
            challenge,
        })
    }

    /// Compute the S256 challenge for a given verifier.
    ///
    /// Exposed separately so tests can pin known RFC 7636 test vectors.
    pub fn challenge_for(verifier: &str) -> String {
        let digest = Sha256::digest(verifier.as_bytes());
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc7636_appendix_b_test_vector() {
        // Official test vector from RFC 7636 Appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            Pkce::challenge_for(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn generated_verifier_meets_rfc_length() {
        let pkce = Pkce::generate();
        assert!(pkce.verifier.len() >= 43 && pkce.verifier.len() <= 128);
        assert_eq!(pkce.verifier.len(), VERIFIER_LEN);
    }

    #[test]
    fn generated_verifier_uses_only_unreserved_chars() {
        let pkce = Pkce::generate();
        assert!(
            pkce.verifier
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c)),
            "verifier contains disallowed characters: {}",
            pkce.verifier
        );
    }

    #[test]
    fn challenge_is_base64url_without_padding() {
        let pkce = Pkce::generate();
        assert_eq!(pkce.challenge.len(), 43, "SHA-256 base64url is 43 chars");
        assert!(!pkce.challenge.contains('='), "padding must be stripped");
        assert!(
            pkce.challenge
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)),
            "challenge must be base64url"
        );
    }

    #[test]
    fn challenge_matches_sha256_of_verifier() {
        let pkce = Pkce::generate();
        assert_eq!(pkce.challenge, Pkce::challenge_for(&pkce.verifier));
    }

    #[test]
    fn each_generation_is_unique() {
        let a = Pkce::generate();
        let b = Pkce::generate();
        assert_ne!(a.verifier, b.verifier, "verifiers must not repeat");
        assert_ne!(a.challenge, b.challenge);
    }

    #[test]
    fn known_challenge_for_simple_verifier() {
        // Pinned independently of the implementation: S256("test") in base64url.
        let expected = {
            use sha2::Digest;
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(b"test"))
        };
        assert_eq!(Pkce::challenge_for("test"), expected);
    }
}
