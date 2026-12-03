//! Host header validation helpers (DNS rebinding defense).

/// Whether `host` is a loopback host (`localhost`, `127.0.0.1`, `[::1]`) with
/// an optional matching `port`.
pub fn is_loopback_host(host: &str, port: u16) -> bool {
    let allowed = [
        format!("localhost:{port}"),
        format!("127.0.0.1:{port}"),
        format!("[::1]:{port}"),
        "localhost".to_owned(),
        "127.0.0.1".to_owned(),
        "[::1]".to_owned(),
    ];
    allowed
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(host))
}

/// Whether `host` matches either a loopback host for `port` or one of
/// `extra_allowed_hosts`.
pub fn is_allowed_host(host: &str, port: u16, extra_allowed_hosts: &[String]) -> bool {
    is_loopback_host(host, port)
        || extra_allowed_hosts
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_host_allows_ipv4_ipv6_and_localhost_with_or_without_port() {
        for host in [
            "localhost",
            "127.0.0.1",
            "[::1]",
            "localhost:7860",
            "127.0.0.1:7860",
            "[::1]:7860",
        ] {
            assert!(is_loopback_host(host, 7860), "expected {host} allowed");
        }
        assert!(!is_loopback_host("localhost:9999", 7860));
        assert!(!is_loopback_host("evil.example.com", 7860));
    }

    #[test]
    fn extra_allowed_hosts_are_matched_case_insensitively() {
        let extra = vec!["Hub.Tailnet.ts.net:8080".to_owned()];
        assert!(is_allowed_host("hub.tailnet.ts.net:8080", 8080, &extra));
        assert!(!is_allowed_host("evil.example.com:8080", 8080, &extra));
    }
}
