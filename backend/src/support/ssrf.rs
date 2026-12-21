use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use thiserror::Error;
use tokio::net::lookup_host;
use url::{Host, Url};

#[derive(Debug, Error)]
pub enum SsrfError {
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    #[error("unsupported URL scheme '{0}': only http and https are allowed")]
    UnsupportedScheme(String),
    #[error("URL is missing a host")]
    MissingHost,
    #[error("failed to resolve host '{host}': {source}")]
    DnsResolution {
        host: String,
        #[source]
        source: std::io::Error,
    },
    #[error("access to private or local address '{0}' is blocked")]
    BlockedAddress(IpAddr),
}

/// Validates that `raw_url` uses `http`/`https` and does not target private or local addresses
/// unless `allow_private` is `true`.
///
/// # Errors
///
/// Returns an `SsrfError` if the URL is invalid, uses a disallowed scheme, fails DNS resolution,
/// or resolves to a blocked address.
pub async fn validate_outbound_url(raw_url: &str, allow_private: bool) -> Result<Url, SsrfError> {
    let url = Url::parse(raw_url).map_err(|err| SsrfError::InvalidUrl(err.to_string()))?;

    let scheme = url.scheme();
    if !matches!(scheme, "http" | "https") {
        return Err(SsrfError::UnsupportedScheme(scheme.to_string()));
    }

    let Some(host) = url.host() else {
        return Err(SsrfError::MissingHost);
    };

    if allow_private {
        return Ok(url);
    }

    match host {
        Host::Ipv4(ip) => {
            let addr = IpAddr::V4(ip);
            if is_blocked_ip(addr) {
                return Err(SsrfError::BlockedAddress(addr));
            }
        }
        Host::Ipv6(ip) => {
            let addr = IpAddr::V6(ip);
            if is_blocked_ip(addr) {
                return Err(SsrfError::BlockedAddress(addr));
            }
        }
        Host::Domain(domain) => {
            let port = url.port_or_known_default().unwrap_or(80);
            let addrs = lookup_host((domain, port))
                .await
                .map_err(|source| SsrfError::DnsResolution {
                    host: domain.to_string(),
                    source,
                })?;

            for socket_addr in addrs {
                if is_blocked_ip(socket_addr.ip()) {
                    return Err(SsrfError::BlockedAddress(socket_addr.ip()));
                }
            }
        }
    }

    Ok(url)
}

/// Returns `true` for loopback, private, link-local, multicast, unspecified, or documentation IPs.
#[must_use]
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        // 0.0.0.0/8 ("this network")
        || a == 0
        // Shared Address Space (RFC 6598): 100.64.0.0/10
        || (a == 100 && (b & 0b1100_0000) == 64)
        // Benchmarking (RFC 2544): 198.18.0.0/15
        || (a == 198 && (b & 0xfe) == 18)
        // IETF protocol assignments: 192.0.0.0/24
        || (a == 192 && b == 0)
        // Reserved (RFC 1112): 240.0.0.0/4
        || a >= 240
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(mapped);
    }

    let segments = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // Unique Local Address (fc00::/7)
        || (segments[0] & 0xfe00) == 0xfc00
        // Link-local (fe80::/10)
        || (segments[0] & 0xffc0) == 0xfe80
        // Deprecated site-local (fec0::/10)
        || (segments[0] & 0xffc0) == 0xfec0
        // IPv4-compatible (::/96): block to avoid loopback aliases like ::127.0.0.1
        || segments[0..6] == [0; 6]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_blocked_ip_should_reject_loopback_private_and_link_local() {
        let blocked = [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.5.10",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "0.1.2.3",
            "198.18.0.1",
            "198.19.255.254",
            "192.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::1",
            "::127.0.0.1",
            "fe80::1",
            "fc00::1",
            "fec0::1",
            "::ffff:127.0.0.1",
        ];

        for raw in blocked {
            let ip: IpAddr = raw.parse().expect("valid test ip");
            assert!(is_blocked_ip(ip), "expected {ip} to be blocked");
        }
    }

    #[test]
    fn is_blocked_ip_should_allow_public_addresses() {
        let allowed = [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "2606:2800:220:1:248:1893:25c8:1946",
        ];

        for raw in allowed {
            let ip: IpAddr = raw.parse().expect("valid test ip");
            assert!(!is_blocked_ip(ip), "expected {ip} to be allowed");
        }
    }

    #[tokio::test]
    async fn validate_outbound_url_should_reject_non_http_schemes() {
        let err = validate_outbound_url("file:///etc/passwd", true)
            .await
            .expect_err("file:// should be rejected");
        assert!(matches!(err, SsrfError::UnsupportedScheme(_)));
    }
}
