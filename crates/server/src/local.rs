//! Keeps other web sites out of the dashboard.
//!
//! Two checks, both before the access token:
//! - When the app listens only on this computer, the address the browser asked
//!   for must be this computer too. A site whose name is made to point at
//!   127.0.0.1 ("DNS rebinding") would otherwise be able to read the globe,
//!   home included.
//! - A request that changes something (download or delete a model, refresh the
//!   feeds, ask) must come from the dashboard's own page, not from a page on
//!   another site that the browser happens to have open.

/// The host part of "host:port", "[::1]:8788" or "host", in lower case.
pub fn host_of(authority: &str) -> String {
    let a = authority.trim();
    let host = if let Some(rest) = a.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        a.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map(|(h, _)| h).unwrap_or(a)
    };
    host.trim_end_matches('.').to_ascii_lowercase()
}

/// "http://127.0.0.1:8788" -> "127.0.0.1:8788". None for "null" or anything without a scheme.
pub fn origin_authority(origin: &str) -> Option<&str> {
    let rest = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://"))?;
    let rest = rest.split('/').next().unwrap_or("");
    (!rest.is_empty() && !rest.contains('@')).then_some(rest)
}

/// This computer's own names and addresses.
pub fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host == "::1"
        || host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
}

/// The Host header is fine: always when serving the network, else only this computer's names.
pub fn host_ok(serving_only_here: bool, host_header: Option<&str>) -> bool {
    match host_header {
        None => true,
        Some(h) => !serving_only_here || is_loopback(&host_of(h)),
    }
}

/// A request that changes something came from the dashboard's own page (or
/// from a program that sends no Origin, like curl or a local AI app).
pub fn write_ok(origin: Option<&str>, fetch_site: Option<&str>, host_header: Option<&str>) -> bool {
    if fetch_site.is_some_and(|s| s.eq_ignore_ascii_case("cross-site")) {
        return false;
    }
    match origin {
        None => true,
        Some(o) => match (origin_authority(o), host_header) {
            (Some(a), Some(h)) => a.eq_ignore_ascii_case(h.trim()),
            (Some(a), None) => is_loopback(&host_of(a)),
            (None, _) => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_and_ports() {
        assert_eq!(host_of("127.0.0.1:8788"), "127.0.0.1");
        assert_eq!(host_of("[::1]:8788"), "::1");
        assert_eq!(host_of("LocalHost"), "localhost");
        assert_eq!(host_of("localhost.:8788"), "localhost");
        assert_eq!(origin_authority("http://[::1]:8788"), Some("[::1]:8788"));
        assert_eq!(origin_authority("null"), None);
        assert_eq!(origin_authority("https://evil.example/x"), Some("evil.example"));
    }

    #[test]
    fn another_name_for_this_computer_is_turned_away() {
        assert!(host_ok(true, Some("127.0.0.1:8788")));
        assert!(host_ok(true, Some("localhost:8788")));
        assert!(host_ok(true, Some("[::1]:8788")));
        assert!(host_ok(true, None));
        // A site's name pointed at 127.0.0.1.
        assert!(!host_ok(true, Some("rebind.evil.example:8788")));
        assert!(!host_ok(true, Some("127.0.0.1.evil.example")));
        // Serving the home network: names like mypc.local are fine.
        assert!(host_ok(false, Some("mypc.local:8788")));
    }

    #[test]
    fn only_the_own_page_can_change_things() {
        let h = Some("127.0.0.1:8788");
        assert!(write_ok(None, None, h), "curl or a local app");
        assert!(write_ok(Some("http://127.0.0.1:8788"), Some("same-origin"), h));
        assert!(!write_ok(Some("https://evil.example"), Some("cross-site"), h));
        assert!(!write_ok(Some("https://evil.example"), None, h));
        assert!(!write_ok(None, Some("cross-site"), h));
        assert!(!write_ok(Some("null"), None, h));
        // Another dashboard port on the same computer is another site.
        assert!(!write_ok(Some("http://127.0.0.1:9999"), None, h));
        assert!(write_ok(Some("http://[::1]:8788"), None, Some("[::1]:8788")));
        assert!(write_ok(Some("http://192.168.1.5:8788"), None, Some("192.168.1.5:8788")));
    }
}
