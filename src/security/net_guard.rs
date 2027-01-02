use super::*;

/// Strictly allow only 127.0.0.1 / localhost / ::1 for local_http_probe
pub fn validate_local_probe_url(raw_url: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(raw_url).map_err(|e| anyhow!("INVALID_URL: {}", e))?;
    match url.scheme() {
        "http" | "https" => {}
        s => bail!("INVALID_SCHEME: only http/https allowed, got '{}'", s),
    }
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("INVALID_URL: missing host"))?
        .to_ascii_lowercase();
    if host != "127.0.0.1" && host != "localhost" && host != "[::1]" && host != "::1" {
        bail!(
            "HOST_FORBIDDEN: local_http_probe only permits 127.0.0.1 or localhost (got '{}')",
            host
        );
    }
    Ok(url)
}

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

fn parse_ip_literal(raw: &str) -> Option<std::net::IpAddr> {
    let trimmed = raw.trim();
    let cleaned = trimmed.strip_prefix("::ffff:").unwrap_or(trimmed);
    cleaned.parse::<std::net::IpAddr>().ok()
}

/// Snapshot all non-unspecified/non-multicast IPv4/IPv6 addresses assigned to local network
/// interfaces (cached for 30s to avoid per-request OS enumeration overhead).
type LocalIpCacheEntry = (Instant, Vec<String>, HashSet<String>);

pub fn local_interface_ips() -> Vec<String> {
    static CACHE: OnceLock<Mutex<LocalIpCacheEntry>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| {
        Mutex::new((
            Instant::now() - Duration::from_secs(60),
            Vec::new(),
            HashSet::new(),
        ))
    });
    if let Ok(mut guard) = lock.lock() {
        if guard.0.elapsed() < Duration::from_secs(30) && !guard.1.is_empty() {
            return guard.1.clone();
        }
        let networks = sysinfo::Networks::new_with_refreshed_list();
        let mut set = HashSet::new();
        let mut list = Vec::new();
        for data in networks.list().values() {
            for net in data.ip_networks() {
                let ip = net.addr;
                if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
                    continue;
                }
                if let std::net::IpAddr::V4(v4) = ip {
                    if v4.is_link_local() {
                        continue;
                    }
                }
                let s = ip.to_string().to_ascii_lowercase();
                if set.insert(s.clone()) {
                    list.push(s);
                }
            }
        }
        list.sort();
        guard.0 = Instant::now();
        guard.1 = list.clone();
        guard.2 = set;
        return list;
    }
    Vec::new()
}

fn is_local_interface_ip(raw: &str) -> bool {
    let Some(ip) = parse_ip_literal(raw) else {
        return false;
    };
    let needle = ip.to_string().to_ascii_lowercase();
    local_interface_ips().iter().any(|x| x == &needle)
}

fn is_loopback_peer(peer_ip: &str) -> bool {
    parse_ip_literal(peer_ip)
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

fn is_private_or_loopback_ip(raw: &str) -> bool {
    parse_ip_literal(raw).map(is_non_global_ip).unwrap_or(false)
}

fn extract_forwarded_host(headers: &http::HeaderMap) -> Option<String> {
    let hdr = |name: &str| -> Option<String> {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    };
    let xf_host = hdr("x-forwarded-host")
        .and_then(|v| v.split(',').next().map(str::trim).map(ToString::to_string))
        .filter(|s| !s.is_empty());
    let fwd_host = hdr("forwarded").as_deref().and_then(|raw| {
        raw.split(',').next().and_then(|entry| {
            entry.split(';').find_map(|part| {
                let (k, v) = part.trim().split_once('=')?;
                if k.trim().eq_ignore_ascii_case("host") {
                    let clean = v.trim().trim_matches('"');
                    if !clean.is_empty() {
                        return Some(clean.to_string());
                    }
                }
                None
            })
        })
    });
    xf_host.or(fwd_host)
}

fn has_reverse_proxy_headers(headers: &http::HeaderMap) -> bool {
    headers.contains_key("x-forwarded-host")
        || headers.contains_key("forwarded")
        || headers.contains_key("cf-connecting-ip")
        || headers.contains_key("cf-ray")
        || (headers.contains_key("x-forwarded-proto")
            && (headers.contains_key("x-forwarded-for") || headers.contains_key("x-real-ip")))
}

fn is_default_loopback_only_rules(rules: &[String]) -> bool {
    !rules.is_empty()
        && rules.iter().all(|r| {
            matches!(
                normalize_host_without_port(r).as_str(),
                "127.0.0.1" | "localhost" | "::1"
            )
        })
}

/// Extract the trusted request host for DNS Rebinding (`server.allowed_hosts`) validation.
/// Reverse-proxy host headers (`X-Forwarded-Host`, `Forwarded: host=...`) are trusted when:
/// - the TCP peer is a local loopback address (local reverse proxy / tunnel / frpc), OR
/// - the raw `Host` header is itself a loopback or private/local IP literal (e.g. Caddy/Nginx
///   on a LAN router, Docker host, or VPS over WireGuard/Tailscale rewriting `Host` to
///   `192.168.8.101:8787` while passing the public domain in `X-Forwarded-Host`).
///
/// Direct non-loopback connections with a non-IP domain in `Host` (e.g. `Host: attacker.com`)
/// always validate the raw `Host` header to prevent `X-Forwarded-Host` spoofing.
pub fn extract_trusted_request_host(headers: &http::HeaderMap, peer_ip: &str) -> String {
    let raw_host = headers
        .get(http::header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_default();

    let norm_raw_host = normalize_host_without_port(&raw_host);
    let raw_host_is_local_ip = matches!(norm_raw_host.as_str(), "localhost" | "127.0.0.1" | "::1")
        || is_private_or_loopback_ip(&norm_raw_host)
        || is_local_interface_ip(&norm_raw_host);

    if is_loopback_peer(peer_ip) || raw_host_is_local_ip {
        if let Some(h) = extract_forwarded_host(headers) {
            let norm_fwd = normalize_host_without_port(&h);
            let fwd_is_local = matches!(norm_fwd.as_str(), "localhost" | "127.0.0.1" | "::1")
                || is_private_or_loopback_ip(&norm_fwd);
            // Never let a non-local raw Host (e.g. browser DNS rebinding `Host: attacker.example`)
            // downgrade/spoof itself to a loopback/private host via `X-Forwarded-Host: localhost`.
            if raw_host_is_local_ip || !fwd_is_local {
                return h;
            }
        }
    }
    raw_host
}

/// Normalize a `Host` / `X-Forwarded-Host` header value by stripping port (handling IPv6 `[::1]:8787`),
/// trailing FQDN dot, and lowercasing.
fn normalize_host_without_port(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return rest[..end].to_string();
        }
    }
    // IPv4 or hostname with optional :port
    let host_only = if trimmed.matches(':').count() == 1 {
        trimmed
            .rsplit_once(':')
            .map(|(host, _port)| host)
            .unwrap_or(&trimmed)
    } else {
        trimmed.as_str()
    };
    host_only.trim_end_matches('.').to_string()
}

/// Validate `request_host` against `server.allowed_hosts` (DNS Rebinding protection, inspired by RustXNG `mcp.allowed_hosts`).
/// When `allowed_hosts` has no non-empty entries, all hosts are allowed for backward compatibility with tunnels & reverse proxies.
/// Supports exact hostnames (port-insensitive), `localhost`/`127.0.0.1`/`::1`, and wildcard subdomains (`*.example.com`).
pub fn check_allowed_host(allowed_hosts: &[String], request_host: &str) -> Result<()> {
    let active_rules: Vec<String> = allowed_hosts
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if active_rules.is_empty() {
        return Ok(());
    }
    let norm_req = normalize_host_without_port(request_host);
    if norm_req.is_empty() {
        bail!("HOST_NOT_ALLOWED: missing Host header while server.allowed_hosts is enforced");
    }
    for r in active_rules {
        if r == "*" {
            return Ok(());
        }
        if let Some(raw_suffix) = r.strip_prefix("*.") {
            let suffix = normalize_host_without_port(raw_suffix);
            if !suffix.is_empty()
                && (norm_req == suffix || norm_req.ends_with(&format!(".{}", suffix)))
            {
                return Ok(());
            }
        } else {
            let norm_rule = normalize_host_without_port(&r);
            if norm_req == norm_rule {
                return Ok(());
            }
        }
    }
    bail!(
        "HOST_NOT_ALLOWED: Host '{}' is not permitted by server.allowed_hosts",
        request_host
    )
}

/// DNS Rebinding defense for incoming HTTP requests on `/mcp`:
/// - Enforces `server.allowed_hosts` (plus any active tunnel public host so tunnels work seamlessly).
/// - Even when `server.allowed_hosts` is empty (legacy config), blocks direct non-loopback `Host`
///   headers arriving on loopback without reverse-proxy/tunnel forwarding headers (classic DNS rebinding).
pub fn check_allowed_host_for_request(
    allowed_hosts: &[String],
    bind_addr: &str,
    tunnel_public_url: Option<&str>,
    headers: &http::HeaderMap,
    peer_ip: &str,
) -> Result<()> {
    let trusted_host = extract_trusted_request_host(headers, peer_ip);
    let active_tunnel_host = tunnel_public_url
        .and_then(|u| url::Url::parse(u.trim()).ok())
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()));

    let mut effective_rules: Vec<String> = allowed_hosts
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    // When the user explicitly configured custom domain rules (i.e. not empty and not just
    // the factory-default loopback-only list), enforce the allowlist strictly (plus any active
    // built-in tunnel public host).
    if !effective_rules.is_empty() && !is_default_loopback_only_rules(&effective_rules) {
        if let Some(th) = active_tunnel_host {
            if !effective_rules.iter().any(|r| r.eq_ignore_ascii_case(&th)) {
                effective_rules.push(th);
            }
        }
        return check_allowed_host(&effective_rules, &trusted_host);
    }

    // Default (`["127.0.0.1", "localhost", "::1"]` or legacy empty `allowed_hosts`):
    // Defend against browser DNS Rebinding (direct hits carrying an unknown external domain
    // without proxy forwarding headers) while seamlessly allowing:
    // - loopback hosts (`127.0.0.1`, `localhost`, `::1`),
    // - configured `bind_addr` host and LAN/Tailscale/WireGuard private IP literals (cannot be DNS-rebound),
    // - active built-in tunnel host, and
    // - reverse-proxied / tunneled requests (Caddy, Nginx, Cloudflare Tunnel, FRP, Tailscale Serve/Funnel).
    let norm_req = normalize_host_without_port(&trusted_host);
    if norm_req.is_empty() {
        return Ok(());
    }
    if matches!(norm_req.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Ok(());
    }
    if is_private_or_loopback_ip(&norm_req) || is_local_interface_ip(&norm_req) {
        return Ok(());
    }
    let bind_host = normalize_host_without_port(bind_addr);
    if !bind_host.is_empty() && bind_host != "0.0.0.0" && bind_host != "::" && norm_req == bind_host
    {
        return Ok(());
    }
    if let Some(ref th) = active_tunnel_host {
        if norm_req == *th {
            return Ok(());
        }
    }
    if has_reverse_proxy_headers(headers) {
        // Defend against browser HTTP DNS-rebinding requests that attach spoofed proxy headers
        // (e.g. `CF-Ray: 1` or `X-Forwarded-Host`) while carrying a non-loopback `http://` Origin.
        let suspicious_browser_origin = headers
            .get(http::header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .and_then(|o| url::Url::parse(o.trim()).ok())
            .map(|u| {
                let h = u
                    .host_str()
                    .unwrap_or("")
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .to_ascii_lowercase();
                let is_local_origin = matches!(h.as_str(), "localhost" | "127.0.0.1" | "::1")
                    || is_private_or_loopback_ip(&h);
                let xf_proto_https = headers
                    .get("x-forwarded-proto")
                    .and_then(|v| v.to_str().ok())
                    .map(|p| p.trim().eq_ignore_ascii_case("https"))
                    .unwrap_or(false);
                u.scheme() == "http" && !is_local_origin && !xf_proto_https
            })
            .unwrap_or(false);
        if !suspicious_browser_origin {
            return Ok(());
        }
    }

    bail!(
        "HOST_NOT_ALLOWED: Host '{}' rejected by default DNS Rebinding protection (add it to server.allowed_hosts if intentional)",
        trusted_host
    )
}

/// Check whether a browser `Origin` header is permitted for cross-origin MCP/API requests.
/// Allows loopback origins (`localhost`, `127.0.0.1`, `::1`), configured `allowed_hosts`,
/// `tunnel.allow_origin`, and the active tunnel public host.
pub fn is_allowed_mcp_origin(
    origin_str: &str,
    allowed_hosts: &[String],
    tunnel_allow_origin: &str,
    tunnel_public_url: Option<&str>,
) -> bool {
    let trimmed = origin_str.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Note: `tunnel.allow_origin` defaults to `"*"` for the tunnel-gui iframe, so never treat `"*"`
    // as a wildcard CORS bypass for `/mcp`; only match an explicit non-wildcard origin if set.
    let explicit_tunnel_origin = tunnel_allow_origin.trim().trim_end_matches('/');
    if !explicit_tunnel_origin.is_empty()
        && explicit_tunnel_origin != "*"
        && trimmed.eq_ignore_ascii_case(explicit_tunnel_origin)
    {
        return true;
    }
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return false;
    };
    let Some(origin_host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    let norm_origin_host = origin_host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if matches!(norm_origin_host.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return true;
    }
    if let Some(th) = tunnel_public_url
        .and_then(|u| url::Url::parse(u.trim()).ok())
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
    {
        if norm_origin_host == th {
            return true;
        }
    }
    let non_empty: Vec<String> = allowed_hosts
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    !non_empty.is_empty() && check_allowed_host(&non_empty, &norm_origin_host).is_ok()
}

/// Check whether an IP address is non-global (loopback, RFC1918 private, link-local, CGNAT, ULA, multicast,
/// IPv4-mapped IPv6, NAT64 `64:ff9b::/96`, or 6to4 `2002::/16`) for SSRF defense.
pub fn is_non_global_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                // "This network" 0.0.0.0/8 (routes to loopback on Unix)
                || o[0] == 0
                // CGNAT 100.64.0.0/10
                || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
                // Benchmarking 198.18.0.0/15
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
                // Reserved 240.0.0.0/4
                || o[0] >= 240
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_non_global_ip(std::net::IpAddr::V4(mapped));
            }
            // Deprecated IPv4-compatible IPv6 ::/96
            #[allow(deprecated)]
            if let Some(compat) = v6.to_ipv4() {
                return is_non_global_ip(std::net::IpAddr::V4(compat));
            }
            let segs = v6.segments();
            let is_ula = (segs[0] & 0xfe00) == 0xfc00;
            let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
            // Deprecated site-local fec0::/10
            let is_site_local = (segs[0] & 0xffc0) == 0xfec0;
            // NAT64 well-known prefix 64:ff9b::/96 & local NAT64 64:ff9b:1::/48
            let is_nat64 = (segs[0] == 0x0064
                && segs[1] == 0xff9b
                && segs[2] == 0
                && segs[3] == 0
                && segs[4] == 0
                && segs[5] == 0)
                || (segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2] == 0x0001);
            // 6to4 2002::/16, Teredo 2001:0000::/32, Documentation 2001:db8::/32, Discard 100::/64
            let is_6to4 = segs[0] == 0x2002;
            let is_teredo = segs[0] == 0x2001 && segs[1] == 0;
            let is_doc = segs[0] == 0x2001 && segs[1] == 0x0db8;
            let is_discard = segs[0] == 0x0100 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0;
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_ula
                || is_link_local
                || is_site_local
                || is_nat64
                || is_6to4
                || is_teredo
                || is_doc
                || is_discard
        }
    }
}

/// Validate an outbound URL for scheme (`http`/`https`) and optionally block localhost / non-global IPs (SSRF defense).
pub fn validate_outbound_url(raw_url: &str, allow_private: bool) -> Result<url::Url> {
    let parsed = url::Url::parse(raw_url.trim())
        .map_err(|e| anyhow!("INVALID_URL: '{}' is not a valid URL ({})", raw_url, e))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        bail!(
            "INVALID_URL_SCHEME: only http:// and https:// are allowed (got '{}')",
            parsed.scheme()
        );
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| anyhow!("INVALID_URL: missing host in '{}'", raw_url))?;
    if !allow_private {
        match parsed.host() {
            Some(url::Host::Ipv4(v4)) => {
                if is_non_global_ip(std::net::IpAddr::V4(v4)) {
                    bail!(
                        "SSRF_BLOCKED: outbound request to non-global IP '{}' is forbidden",
                        v4
                    );
                }
            }
            Some(url::Host::Ipv6(v6)) => {
                if is_non_global_ip(std::net::IpAddr::V6(v6)) {
                    bail!(
                        "SSRF_BLOCKED: outbound request to non-global IP '{}' is forbidden",
                        v6
                    );
                }
            }
            Some(url::Host::Domain(dom)) => {
                let lower = dom.trim_end_matches('.').to_ascii_lowercase();
                if lower == "localhost"
                    || lower.ends_with(".localhost")
                    || lower.ends_with(".local")
                    || lower.ends_with(".internal")
                {
                    bail!(
                        "SSRF_BLOCKED: outbound request to local/internal hostname '{}' is forbidden",
                        host
                    );
                }
            }
            None => bail!("INVALID_URL: missing host in '{}'", raw_url),
        }
    }
    Ok(parsed)
}

/// Async SSRF defense: performs `validate_outbound_url` AND resolves domain hostnames via DNS,
/// rejecting any resolved non-global IP (blocks `127.0.0.1.nip.io`, DNS rebinding to RFC1918/link-local/metadata IPs).
pub async fn validate_outbound_url_resolved(
    raw_url: &str,
    allow_private: bool,
) -> Result<url::Url> {
    let parsed = validate_outbound_url(raw_url, allow_private)?;
    if allow_private {
        return Ok(parsed);
    }
    if let Some(url::Host::Domain(dom)) = parsed.host() {
        let port = parsed.port_or_known_default().unwrap_or(443);
        let lookup = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            tokio::net::lookup_host((dom, port)),
        )
        .await
        .map_err(|_| anyhow!("SSRF_DNS_TIMEOUT: DNS lookup timed out for '{}'", dom))?
        .map_err(|e| anyhow!("SSRF_DNS_ERROR: DNS lookup failed for '{}': {}", dom, e))?;

        let mut saw_any = false;
        for addr in lookup {
            saw_any = true;
            if is_non_global_ip(addr.ip()) {
                bail!(
                    "SSRF_BLOCKED: domain '{}' resolved to non-global IP '{}'",
                    dom,
                    addr.ip()
                );
            }
        }
        if !saw_any {
            bail!(
                "SSRF_DNS_ERROR: domain '{}' resolved to zero addresses",
                dom
            );
        }
    }
    Ok(parsed)
}

/// Custom `reqwest::dns::Resolve` implementation that validates every resolved IP against
/// `is_non_global_ip` before returning `SocketAddr`s to hyper/reqwest.
/// Eliminates DNS Rebinding TOCTOU and redirect-hop DNS bypasses.
#[derive(Debug, Default)]
pub struct SsrfSafeDnsResolver;

impl reqwest::dns::Resolve for SsrfSafeDnsResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let lower = host.trim_end_matches('.').to_ascii_lowercase();
            if lower == "localhost"
                || lower.ends_with(".localhost")
                || lower.ends_with(".local")
                || lower.ends_with(".internal")
            {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!(
                        "SSRF_BLOCKED: local/internal hostname '{}' is forbidden",
                        host
                    ),
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            let lookup = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                tokio::net::lookup_host((host.as_str(), 0)),
            )
            .await
            .map_err(|_| {
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("SSRF_DNS_TIMEOUT: DNS lookup timed out for '{}'", host),
                )) as Box<dyn std::error::Error + Send + Sync>
            })?
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;

            let mut addrs: Vec<std::net::SocketAddr> = Vec::new();
            for addr in lookup {
                if is_non_global_ip(addr.ip()) {
                    return Err(Box::new(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        format!(
                            "SSRF_BLOCKED: domain '{}' resolved to non-global IP '{}'",
                            host,
                            addr.ip()
                        ),
                    ))
                        as Box<dyn std::error::Error + Send + Sync>);
                }
                addrs.push(addr);
            }
            if addrs.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!(
                        "SSRF_DNS_ERROR: domain '{}' resolved to zero addresses",
                        host
                    ),
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Enforce a global UTF-8 safe output byte budget across MCP text contents (preserves images untouched).
/// Returns `true` if any content item was truncated.
pub fn enforce_output_budget_contents(
    contents: &mut [rmcp::model::Content],
    max_bytes: usize,
) -> bool {
    if max_bytes == 0 {
        return false;
    }
    let mut remaining = max_bytes;
    let mut truncated_any = false;
    for item in contents.iter_mut() {
        if let rmcp::model::RawContent::Text(txt) = &mut item.raw {
            if remaining == 0 {
                if !txt.text.is_empty() {
                    truncated_any = true;
                    txt.text = "[OUTPUT_TRUNCATED: omitted]".to_string();
                }
                continue;
            }
            if txt.text.len() > remaining {
                truncated_any = true;
                let total = txt.text.len();
                let mut cut = remaining.saturating_sub(80);
                while cut > 0 && !txt.text.is_char_boundary(cut) {
                    cut -= 1;
                }
                txt.text.truncate(cut);
                txt.text.push_str(&format!(
                    "\n... [OUTPUT_TRUNCATED: showing {} of {} bytes (global limit {} bytes)]",
                    cut, total, max_bytes
                ));
                remaining = 0;
            } else {
                remaining = remaining.saturating_sub(txt.text.len());
            }
        }
    }
    truncated_any
}
