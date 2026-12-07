use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use dashmap::DashMap;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::Url;

/// Check whether an IP address is private, loopback, link-local, multicast, or cloud metadata.
pub fn is_restricted_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_restricted_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_restricted_v4(mapped);
            }
            is_restricted_v6(v6)
        }
    }
}

fn is_restricted_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || ip.is_unspecified()
        // CGNAT 100.64.0.0/10
        || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
        // Benchmark 198.18.0.0/15
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        // Reserved 240.0.0.0/4
        || o[0] >= 240
}

fn is_restricted_v6(ip: Ipv6Addr) -> bool {
    let segs = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // Unique local fc00::/7
        || (segs[0] & 0xfe00) == 0xfc00
        // Link-local fe80::/10
        || (segs[0] & 0xffc0) == 0xfe80
        // Site-local fec0::/10 (deprecated)
        || (segs[0] & 0xffc0) == 0xfec0
        // Documentation 2001:db8::/32
        || (segs[0] == 0x2001 && segs[1] == 0x0db8)
}

/// Validate a configurable upstream URL against SSRF rules.
/// Returns the normalized URL with trailing slashes stripped.
pub fn validate_upstream_url(raw: &str, allow_private: bool) -> Result<String> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|_| anyhow::anyhow!("must be a valid http(s) URL"))?;
    match parsed.scheme() {
        "https" | "http" => {}
        _ => bail!("URL scheme must be http or https"),
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        bail!("URL must not embed username or password credentials");
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("URL must include a hostname"))?;
    if !allow_private {
        let lower = host.to_lowercase();
        if lower == "localhost"
            || lower.ends_with(".localhost")
            || lower.ends_with(".local")
            || lower.ends_with(".internal")
            || lower == "metadata.google.internal"
        {
            bail!("upstream host '{host}' is blocked by SSRF protection (set ALLOW_PRIVATE_UPSTREAMS=true to allow private networks)");
        }
        if let Ok(ip) = host
            .trim_matches(|c| c == '[' || c == ']')
            .parse::<IpAddr>()
        {
            if is_restricted_ip(ip) {
                bail!("upstream IP '{ip}' is blocked by SSRF protection (set ALLOW_PRIVATE_UPSTREAMS=true to allow private networks)");
            }
        }
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

/// Custom Reqwest DNS resolver that validates every resolved IP address at connect time
/// to defeat DNS rebinding SSRF attacks.
#[derive(Debug, Clone)]
pub struct SafeDnsResolver {
    pub allow_private: bool,
}

impl SafeDnsResolver {
    pub fn new(allow_private: bool) -> Arc<Self> {
        Arc::new(Self { allow_private })
    }
}

impl Resolve for SafeDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let allow_private = self.allow_private;
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            let mut safe: Vec<SocketAddr> = Vec::new();
            for addr in addrs {
                if !allow_private && is_restricted_ip(addr.ip()) {
                    let err = std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        format!(
                            "SSRF protection blocked upstream '{}' resolving to restricted IP {}",
                            host,
                            addr.ip()
                        ),
                    );
                    return Err(Box::new(err) as Box<dyn std::error::Error + Send + Sync>);
                }
                safe.push(addr);
            }
            if safe.is_empty() {
                let err = std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("no DNS records found for '{host}'"),
                );
                return Err(Box::new(err) as Box<dyn std::error::Error + Send + Sync>);
            }
            let iter: Addrs = Box::new(safe.into_iter());
            Ok(iter)
        })
    }
}

/// Bounded sliding-window rate limiter with automatic stale entry eviction.
#[derive(Debug)]
pub struct WindowRateLimiter {
    window: Duration,
    max_entries: usize,
    buckets: DashMap<String, WindowEntry>,
}

#[derive(Debug, Clone, Copy)]
struct WindowEntry {
    count: u32,
    window_start: Instant,
}

impl WindowRateLimiter {
    pub fn new(window: Duration, max_entries: usize) -> Self {
        Self {
            window,
            max_entries: max_entries.max(64),
            buckets: DashMap::new(),
        }
    }

    /// Check if the key is currently blocked without incrementing the counter.
    pub fn is_blocked(&self, key: &str, limit: u32) -> bool {
        if let Some(entry) = self.buckets.get(key) {
            if entry.window_start.elapsed() < self.window {
                return entry.count >= limit;
            }
        }
        false
    }

    /// Record a hit and return `true` if allowed (`count <= limit`), `false` if exceeded.
    pub fn check_and_record(&self, key: &str, limit: u32) -> bool {
        if limit == 0 {
            return true;
        }
        let now = Instant::now();
        if self.buckets.len() >= self.max_entries {
            self.evict_expired(now);
        }
        let mut entry = self.buckets.entry(key.to_string()).or_insert(WindowEntry {
            count: 0,
            window_start: now,
        });
        if now.duration_since(entry.window_start) >= self.window {
            entry.count = 1;
            entry.window_start = now;
            return true;
        }
        entry.count = entry.count.saturating_add(1);
        entry.count <= limit
    }

    /// Increment a failure counter (for login brute-force protection).
    pub fn record_failure(&self, key: &str) {
        let now = Instant::now();
        if self.buckets.len() >= self.max_entries {
            self.evict_expired(now);
        }
        let mut entry = self.buckets.entry(key.to_string()).or_insert(WindowEntry {
            count: 0,
            window_start: now,
        });
        if now.duration_since(entry.window_start) >= self.window {
            entry.count = 1;
            entry.window_start = now;
        } else {
            entry.count = entry.count.saturating_add(1);
        }
    }

    pub fn clear_key(&self, key: &str) {
        self.buckets.remove(key);
    }

    fn evict_expired(&self, now: Instant) {
        self.buckets
            .retain(|_, v| now.duration_since(v.window_start) < self.window);
        if self.buckets.len() >= self.max_entries {
            // Drop oldest entries if still full under distributed flood
            let to_remove: Vec<String> = self
                .buckets
                .iter()
                .take(self.max_entries / 4)
                .map(|e| e.key().clone())
                .collect();
            for k in to_remove {
                self.buckets.remove(&k);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssrf_blocks_private_and_metadata_ips() {
        assert!(is_restricted_ip("127.0.0.1".parse().unwrap()));
        assert!(is_restricted_ip("10.0.0.1".parse().unwrap()));
        assert!(is_restricted_ip("172.16.5.1".parse().unwrap()));
        assert!(is_restricted_ip("192.168.1.1".parse().unwrap()));
        assert!(is_restricted_ip("169.254.169.254".parse().unwrap()));
        assert!(is_restricted_ip("::1".parse().unwrap()));
        assert!(is_restricted_ip("fe80::1".parse().unwrap()));
        assert!(is_restricted_ip("fd00::1".parse().unwrap()));
        assert!(!is_restricted_ip("1.1.1.1".parse().unwrap()));
        assert!(!is_restricted_ip("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn ssrf_url_validation() {
        assert!(validate_upstream_url("https://api.openai.com/v1/", false).is_ok());
        assert_eq!(
            validate_upstream_url("https://api.openai.com/v1/", false).unwrap(),
            "https://api.openai.com/v1"
        );
        assert!(validate_upstream_url("http://127.0.0.1:8000", false).is_err());
        assert!(validate_upstream_url("http://169.254.169.254/latest/meta-data", false).is_err());
        assert!(validate_upstream_url("http://localhost:11434", false).is_err());
        assert!(validate_upstream_url("file:///etc/passwd", false).is_err());
        assert!(validate_upstream_url("http://user:pass@api.openai.com", false).is_err());
        assert!(validate_upstream_url("http://127.0.0.1:8000", true).is_ok());
    }

    #[test]
    fn window_rate_limiter_enforces_limits() {
        let rl = WindowRateLimiter::new(Duration::from_secs(60), 100);
        assert!(rl.check_and_record("ip1", 2));
        assert!(rl.check_and_record("ip1", 2));
        assert!(!rl.check_and_record("ip1", 2));
        assert!(rl.is_blocked("ip1", 2));
        rl.clear_key("ip1");
        assert!(!rl.is_blocked("ip1", 2));
    }
}
