use std::path::Path;
use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use rand::Rng as _;
use rand::RngExt;
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

const PREFIX: &str = "enc:v1:";
const NONCE_LEN: usize = 16;
const TAG_LEN: usize = 32;

static PERSISTED_APP_KEY: OnceLock<String> = OnceLock::new();

fn hmac_bytes(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts keys of any length");
    for part in parts {
        mac.update(part);
    }
    let out = mac.finalize().into_bytes();
    let mut buf = [0u8; 32];
    buf.copy_from_slice(&out);
    buf
}

fn derive_keys(secret: &str) -> ([u8; 32], [u8; 32]) {
    let enc_key = hmac_bytes(secret.as_bytes(), &[b"mion:secret-box:enc:v1"]);
    let mac_key = hmac_bytes(secret.as_bytes(), &[b"mion:secret-box:mac:v1"]);
    (enc_key, mac_key)
}

fn xor_keystream(enc_key: &[u8; 32], nonce: &[u8; NONCE_LEN], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut counter: u64 = 0;
    for chunk in data.chunks(32) {
        let ctr = counter.to_be_bytes();
        let block = hmac_bytes(enc_key, &[nonce, &ctr]);
        for (byte, mask) in chunk.iter().zip(block.iter()) {
            out.push(byte ^ mask);
        }
        counter = counter.wrapping_add(1);
    }
    out
}

/// Returns the configured `APP_KEY`, if set and non-empty.
#[must_use]
pub fn app_key() -> Option<String> {
    std::env::var("APP_KEY")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| PERSISTED_APP_KEY.get().cloned())
}

fn load_or_create_app_key(data_dir: &Path) -> Result<String, String> {
    let path = data_dir.join("app_key");
    if let Ok(contents) = std::fs::read_to_string(&path) {
        let trimmed = contents.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }
    std::fs::create_dir_all(data_dir)
        .map_err(|err| format!("Failed to create data directory {}: {err}", data_dir.display()))?;
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let key = format!("base64:{}", STANDARD.encode(bytes));
    let tmp_path = data_dir.join("app_key.tmp");
    std::fs::write(&tmp_path, format!("{key}\n"))
        .map_err(|err| format!("Failed to write {}: {err}", tmp_path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp_path, &path).map_err(|err| format!("Failed to persist {}: {err}", path.display()))?;
    Ok(key)
}

/// Ensures `APP_KEY` is available for the process.
///
/// When `APP_KEY` is unset or empty, reads or generates a key persisted at
/// `<DATA_DIR>/db/app_key` (alongside the SQLite database so Docker volumes keep it)
/// and supplies it to the application environment.
///
/// # Errors
///
/// Returns a message when the key cannot be generated or persisted.
pub fn ensure_app_key() -> Result<String, String> {
    if let Some(existing) = app_key() {
        return Ok(existing);
    }
    let data_dir = std::env::var("DATA_DIR")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "storage/app".to_string());
    let key = load_or_create_app_key(&Path::new(&data_dir).join("db"))?;
    let _ = PERSISTED_APP_KEY.set(key.clone());
    Ok(key)
}

/// Returns `true` when `value` is already encrypted with this module's format.
#[must_use]
pub fn is_encrypted(value: &str) -> bool {
    value.starts_with(PREFIX)
}

/// Encrypts a secret string using Encrypt-then-MAC (`HMAC-SHA256` CTR + `HMAC-SHA256` tag).
///
/// Empty strings and already-encrypted strings are returned unchanged.
#[must_use]
pub fn encrypt_with_key(secret: &str, plaintext: &str) -> String {
    if plaintext.is_empty() || is_encrypted(plaintext) || secret.is_empty() {
        return plaintext.to_string();
    }
    let (enc_key, mac_key) = derive_keys(secret);
    let mut nonce = [0u8; NONCE_LEN];
    rand::rng().fill(&mut nonce);

    let ciphertext = xor_keystream(&enc_key, &nonce, plaintext.as_bytes());
    let tag = hmac_bytes(&mac_key, &[b"v1", &nonce, &ciphertext]);

    let mut combined = Vec::with_capacity(NONCE_LEN + ciphertext.len() + TAG_LEN);
    combined.extend_from_slice(&nonce);
    combined.extend_from_slice(&ciphertext);
    combined.extend_from_slice(&tag);
    format!("{PREFIX}{}", STANDARD.encode(combined))
}

/// Decrypts a value encrypted by `encrypt_with_key`.
///
/// Plaintext values without the `enc:v1:` prefix are returned as-is for backward compatibility.
#[must_use]
pub fn decrypt_with_key(secret: &str, value: &str) -> Option<String> {
    if !is_encrypted(value) {
        return Some(value.to_string());
    }
    if secret.is_empty() {
        return None;
    }
    let encoded = value.strip_prefix(PREFIX)?;
    let combined = STANDARD.decode(encoded).ok()?;
    if combined.len() < NONCE_LEN + TAG_LEN {
        return None;
    }
    let (nonce_slice, rest) = combined.split_at(NONCE_LEN);
    let (ciphertext, tag_slice) = rest.split_at(rest.len() - TAG_LEN);

    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(nonce_slice);

    let (enc_key, mac_key) = derive_keys(secret);
    let mut mac = HmacSha256::new_from_slice(&mac_key).expect("HMAC accepts keys of any length");
    mac.update(b"v1");
    mac.update(&nonce);
    mac.update(ciphertext);
    mac.verify_slice(tag_slice).ok()?;

    let plaintext = xor_keystream(&enc_key, &nonce, ciphertext);
    String::from_utf8(plaintext).ok()
}

/// Encrypts using `APP_KEY` from the environment when available.
#[must_use]
pub fn encrypt_if_configured(plaintext: &str) -> String {
    match app_key() {
        Some(key) => encrypt_with_key(&key, plaintext),
        None => plaintext.to_string(),
    }
}

/// Decrypts using `APP_KEY` from the environment. Returns `None` if an encrypted value cannot be opened.
#[must_use]
pub fn decrypt_if_configured(value: &str) -> Option<String> {
    if !is_encrypted(value) {
        return Some(value.to_string());
    }
    let key = app_key()?;
    decrypt_with_key(&key, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_tampering_or_wrong_key() {
        let key = "base64:dGVzdC1zZWNyZXQta2V5LWZvci1taW9u";
        let secret = "sk-live-super-secret-value";
        let enc = encrypt_with_key(key, secret);
        assert!(enc.starts_with(PREFIX));
        assert!(!enc.contains(secret));
        assert_eq!(decrypt_with_key(key, &enc).as_deref(), Some(secret));
        assert_eq!(decrypt_with_key("wrong-key", &enc), None);

        // Encrypting an already encrypted value is a no-op.
        assert_eq!(encrypt_with_key(key, &enc), enc);

        // Tampering with ciphertext/tag fails authentication.
        let mut tampered = enc.clone();
        let last = tampered.pop().expect("non-empty");
        tampered.push(if last == 'A' { 'B' } else { 'A' });
        assert_eq!(decrypt_with_key(key, &tampered), None);

        // Legacy plaintext values pass through unchanged.
        assert_eq!(decrypt_with_key(key, "legacy-plain").as_deref(), Some("legacy-plain"));
    }

    #[test]
    fn empty_values_stay_empty() {
        assert_eq!(encrypt_with_key("key", ""), "");
        assert_eq!(decrypt_with_key("key", "").as_deref(), Some(""));
    }

    #[test]
    fn persisted_app_key_is_reused_and_valid() {
        let dir = std::env::temp_dir().join(format!("mion-app-key-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = load_or_create_app_key(&dir).expect("generated key");
        assert!(first.starts_with("base64:"));
        assert!(dir.join("app_key").exists());
        let second = load_or_create_app_key(&dir).expect("loaded key");
        assert_eq!(first, second);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
