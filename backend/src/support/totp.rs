use hmac::{Hmac, KeyInit, Mac};
use rand::Rng;
use sha1::Sha1;

use crate::support::auth::{constant_time_eq, hash_token};

type HmacSha1 = Hmac<Sha1>;

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn generate_secret() -> String {
    let mut bytes = [0u8; 20];
    rand::rng().fill_bytes(&mut bytes);
    base32_encode(&bytes)
}

fn base32_encode(input: &[u8]) -> String {
    let mut output = String::with_capacity(input.len().div_ceil(5) * 8);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for &byte in input {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let index = ((buffer >> bits) & 0x1f) as usize;
            output.push(BASE32_ALPHABET[index] as char);
        }
    }
    if bits > 0 {
        let index = ((buffer << (5 - bits)) & 0x1f) as usize;
        output.push(BASE32_ALPHABET[index] as char);
    }
    output
}

fn base32_decode(input: &str) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for ch in input.chars() {
        if ch == '=' || ch.is_whitespace() {
            continue;
        }
        let value = match ch.to_ascii_uppercase() {
            'A'..='Z' => ch.to_ascii_uppercase() as u32 - b'A' as u32,
            '2'..='7' => ch as u32 - b'2' as u32 + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            output.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(output)
}

fn hotp(secret: &str, counter: u64) -> Option<String> {
    let key = base32_decode(secret)?;
    if key.is_empty() {
        return None;
    }
    let mut mac = HmacSha1::new_from_slice(&key).ok()?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest[digest.len() - 1] & 0x0f);
    let binary = (u32::from(digest[offset]) & 0x7f) << 24
        | u32::from(digest[offset + 1]) << 16
        | u32::from(digest[offset + 2]) << 8
        | u32::from(digest[offset + 3]);
    Some(format!("{:06}", binary % 1_000_000))
}

/// Generates the 6-digit TOTP code for `time_secs`.
#[must_use]
pub fn code_at(secret: &str, time_secs: u64) -> Option<String> {
    hotp(secret, time_secs / 30)
}

/// Verifies a TOTP code within the ±1 step window and returns the matched time step.
#[must_use]
pub fn verify_code_with_step(secret: &str, code: &str, time_secs: u64) -> Option<u64> {
    let trimmed = code.trim();
    if trimmed.len() != 6 || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let step = time_secs / 30;
    for offset in [-1i64, 0, 1] {
        let counter = i64::try_from(step).ok()?.checked_add(offset)?;
        if counter < 0 {
            continue;
        }
        let counter = u64::try_from(counter).ok()?;
        if hotp(secret, counter).is_some_and(|expected| constant_time_eq(expected.as_bytes(), trimmed.as_bytes())) {
            return Some(counter);
        }
    }
    None
}

/// Returns whether `code` is a valid TOTP code within the ±1 step window.
#[must_use]
pub fn verify_code(secret: &str, code: &str, time_secs: u64) -> bool {
    verify_code_with_step(secret, code, time_secs).is_some()
}

pub fn generate_recovery_codes(count: usize) -> Vec<String> {
    let mut rng = rand::rng();
    (0..count)
        .map(|_| {
            let mut bytes = [0u8; 5];
            rng.fill_bytes(&mut bytes);
            base32_encode(&bytes)
        })
        .collect()
}

pub fn hash_recovery_code(code: &str) -> String {
    let normalized: String = code
        .trim()
        .chars()
        .filter(|ch| *ch != '-' && !ch.is_whitespace())
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    hash_token(&normalized)
}

/// Returns the remaining hashed recovery codes when `code` matches one of them.
pub fn consume_recovery_code(hashes_json: &str, code: &str) -> Option<Vec<String>> {
    let hashes: Vec<String> = serde_json::from_str(hashes_json).ok()?;
    let candidate = hash_recovery_code(code);
    let mut matched = false;
    let remaining: Vec<String> = hashes
        .into_iter()
        .filter(|hash| {
            if !matched && constant_time_eq(hash.as_bytes(), candidate.as_bytes()) {
                matched = true;
                false
            } else {
                true
            }
        })
        .collect();
    matched.then_some(remaining)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_roundtrip() {
        let encoded = base32_encode(b"Hello!\xff");
        assert_eq!(base32_decode(&encoded).as_deref(), Some(&b"Hello!\xff"[..]));
    }

    #[test]
    fn rfc6238_sha1_vectors() {
        // Base32 of ASCII "12345678901234567890"
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        assert_eq!(code_at(secret, 59).as_deref(), Some("287082"));
        assert_eq!(code_at(secret, 1111111109).as_deref(), Some("081804"));
        assert!(verify_code(secret, "287082", 60));
        assert!(!verify_code(secret, "000000", 60));
        assert_eq!(verify_code_with_step(secret, "287082", 60), Some(1));
    }

    #[test]
    fn recovery_codes_are_consumed_once() {
        let codes = generate_recovery_codes(3);
        let hashes = serde_json::to_string(&codes.iter().map(|c| hash_recovery_code(c)).collect::<Vec<_>>())
            .expect("serialize hashes");
        let remaining = consume_recovery_code(&hashes, &codes[1]).expect("code should match");
        assert_eq!(remaining.len(), 2);
        assert!(consume_recovery_code(&serde_json::to_string(&remaining).unwrap(), &codes[1]).is_none());
    }
}
