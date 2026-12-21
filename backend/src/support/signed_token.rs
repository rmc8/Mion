use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// Claims embedded in a signed short-lived token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenClaims {
    pub user_id: u64,
    pub resource: Option<u64>,
}

fn mac(secret: &str, payload: &str) -> HmacSha256 {
    // HMAC accepts keys of any length, so this cannot fail.
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(payload.as_bytes());
    mac
}

/// Issues a signed token bound to `purpose`, `user_id`, and optional `resource`.
#[must_use]
pub fn issue(secret: &str, purpose: &str, user_id: u64, resource: Option<u64>, ttl_secs: u64, now_secs: u64) -> String {
    let expires = now_secs.saturating_add(ttl_secs);
    let payload = format!("{purpose}|{user_id}|{}|{expires}", resource.unwrap_or(0));
    let signature = hex::encode(mac(secret, &payload).finalize().into_bytes());
    format!("{}.{}", hex::encode(payload.as_bytes()), signature)
}

/// Verifies a signed token and returns its claims when the purpose matches and it has not expired.
#[must_use]
pub fn verify(secret: &str, purpose: &str, token: &str, now_secs: u64) -> Option<TokenClaims> {
    let (payload_hex, signature_hex) = token.trim().split_once('.')?;
    let payload_bytes = hex::decode(payload_hex).ok()?;
    let payload = String::from_utf8(payload_bytes).ok()?;
    let signature = hex::decode(signature_hex).ok()?;
    mac(secret, &payload).verify_slice(&signature).ok()?;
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
