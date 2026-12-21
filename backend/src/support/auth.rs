use rand::Rng;
use sha2::{Digest, Sha256};

/// Prefix attached to newly generated API keys for easy identification.
pub const API_KEY_PREFIX: &str = "mion_";

/// Dummy bcrypt hash (cost 12) used to equalize response time for unknown accounts.
pub const DUMMY_BCRYPT_HASH: &str = "$2b$12$C6UzMDM.H6dfI/f/IKcEeO7eW8x7xG0xG0xG0xG0xG0xG0xG0xG0u";

const TOKEN_RANDOM_BYTES: usize = 32;
const PREFIX_VISIBLE_CHARS: usize = 12;

/// A newly generated secret token split into plaintext (shown once), display prefix, and SHA-256 hash.
pub struct GeneratedToken {
    pub plaintext: String,
    pub prefix: String,
    pub hash: String,
}

/// Generates a cryptographically random token prefixed with `token_prefix`.
#[must_use]
pub fn generate_token(token_prefix: &str) -> GeneratedToken {
    let mut bytes = [0u8; TOKEN_RANDOM_BYTES];
    rand::rng().fill_bytes(&mut bytes);

    let plaintext = format!("{token_prefix}{}", hex::encode(bytes));
    let prefix: String = plaintext.chars().take(PREFIX_VISIBLE_CHARS).collect();
    let hash = hash_token(&plaintext);

    GeneratedToken {
        plaintext,
        prefix,
        hash,
    }
}

/// Compares two byte slices in constant time for equal length inputs.
#[must_use]
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter().zip(right.iter()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// Returns the configured application key used for signing short-lived tokens.
#[must_use]
pub fn app_secret() -> Option<String> {
    laravel::config().app.key.clone().filter(|key| !key.is_empty())
}

/// Computes the lowercase hex SHA-256 digest for storing or looking up API keys and invite codes.
#[must_use]
pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_token_produces_matching_hash_and_prefix() {
        let token = generate_token("mion_");
        assert!(token.plaintext.starts_with(&token.prefix));
        assert_eq!(token.hash, hash_token(&token.plaintext));
    }

    #[test]
    fn generate_token_produces_distinct_values() {
        let first = generate_token("mion_");
        let second = generate_token("mion_");
        assert_ne!(first.plaintext, second.plaintext);
    }
}
