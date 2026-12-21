use sha2::{Digest, Sha256};

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        let digest = Sha256::digest(key);
        block[..32].copy_from_slice(&digest);
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner_pad = [0x36u8; 64];
    let mut outer_pad = [0x5cu8; 64];
    for index in 0..64 {
        inner_pad[index] ^= block[index];
        outer_pad[index] ^= block[index];
    }
    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(data);
    let inner_hash = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter().zip(right.iter()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// Claims embedded in a signed short-lived token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenClaims {
    pub user_id: u64,
    pub resource: Option<u64>,
}

fn sign(secret: &str, payload: &str) -> String {
    hex::encode(hmac_sha256(secret.as_bytes(), payload.as_bytes()))
}

/// Issues a signed token bound to `purpose`, `user_id`, and optional `resource`.
#[must_use]
pub fn issue(secret: &str, purpose: &str, user_id: u64, resource: Option<u64>, ttl_secs: u64, now_secs: u64) -> String {
    let expires = now_secs.saturating_add(ttl_secs);
    let payload = format!("{purpose}|{user_id}|{}|{expires}", resource.unwrap_or(0));
    let signature = sign(secret, &payload);
    format!("{}.{}", hex::encode(payload.as_bytes()), signature)
}

/// Verifies a signed token and returns its claims when the purpose matches and it has not expired.
#[must_use]
pub fn verify(secret: &str, purpose: &str, token: &str, now_secs: u64) -> Option<TokenClaims> {
    let (payload_hex, signature_hex) = token.trim().split_once('.')?;
    let payload_bytes = hex::decode(payload_hex).ok()?;
    let payload = String::from_utf8(payload_bytes).ok()?;
    let expected = mac_bytes(secret, &payload);
    let signature = hex::decode(signature_hex).ok()?;
    if !constant_time_eq(&expected, &signature) {
        return None;
    }
    let mut parts = payload.split('|');
    let token_purpose = parts.next()?;
    if token_purpose != purpose {
        return None;
    }
    let user_id: u64 = parts.next()?.parse().ok()?;
    let resource_raw: u64 = parts.next()?.parse().ok()?;
    let expires: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || now_secs > expires {
        return None;
    }
    Some(TokenClaims {
        user_id,
        resource: (resource_raw != 0).then_some(resource_raw),
    })
}

fn mac_bytes(secret: &str, payload: &str) -> [u8; 32] {
    hmac_sha256(secret.as_bytes(), payload.as_bytes())
}

/// Current Unix time in seconds.
#[must_use]
pub fn now_unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issued_token_round_trips_and_rejects_tampering_and_expiry() {
        let secret = "test-secret";
        let token = issue(secret, "cast", 7, Some(42), 60, 1000);
        assert_eq!(
            verify(secret, "cast", &token, 1059),
            Some(TokenClaims {
                user_id: 7,
                resource: Some(42),
            })
        );
        assert_eq!(verify(secret, "cast", &token, 1061), None);
        assert_eq!(verify(secret, "abs", &token, 1000), None);
        assert_eq!(verify("other-secret", "cast", &token, 1000), None);

        let mut tampered = token.clone();
        tampered.replace_range(0..1, if token.starts_with('0') { "1" } else { "0" });
        assert_eq!(verify(secret, "cast", &tampered, 1000), None);
        assert_eq!(verify(secret, "cast", "not-a-token", 1000), None);
    }
}
