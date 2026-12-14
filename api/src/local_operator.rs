use std::net::{IpAddr, SocketAddr};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, HeaderMap, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};

/// Admits only requests made from the machine the service runs on.
///
/// Destructive operator actions (wiping activity logs, running raw SQL) must
/// not be reachable from the network the service listens on. The peer address
/// comes from `ConnectInfo`, so a router served without it refuses everything.
/// The `Host` and `Origin` checks keep a page opened in a local browser (DNS
/// rebinding or a cross-site form post) from riding on the loopback peer.
pub async fn require_local_operator(req: Request<Body>, next: Next) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip());

    if !peer.is_some_and(is_loopback) || !headers_are_local(req.headers()) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": "This action is only allowed from the T3000 host machine"
            })),
        )
            .into_response();
    }

    next.run(req).await
}

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

fn headers_are_local(headers: &HeaderMap) -> bool {
    let host = match headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        Some(h) => h,
        None => return false,
    };
    if !authority_is_loopback(host) {
        return false;
    }

    match headers.get(header::ORIGIN) {
        None => true,
        Some(value) => {
            let Ok(origin) = value.to_str() else { return false };
            let rest = origin
                .strip_prefix("http://")
                .or_else(|| origin.strip_prefix("https://"));
            rest.is_some_and(|authority| !authority.contains('/') && authority_is_loopback(authority))
        }
    }
}

fn authority_is_loopback(authority: &str) -> bool {
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        match stripped.split_once(']') {
            Some((h, after)) if after.is_empty() || after.starts_with(':') => h,
            _ => return false,
        }
    } else {
        match authority.rsplit_once(':') {
            Some((h, port)) if !h.contains(':') && port.chars().all(|c| c.is_ascii_digit()) => h,
            Some(_) => return false,
            None => authority,
        }
    };

    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<IpAddr>().is_ok_and(is_loopback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_authorities() {
        for ok in ["localhost", "localhost:9103", "LOCALHOST:3003", "127.0.0.1:9103", "[::1]:9103", "[::1]"] {
            assert!(authority_is_loopback(ok), "{ok}");
        }
        for bad in [
            "192.168.1.10:9103",
            "evil.example:9103",
            "localhost.evil.example",
            "127.0.0.1.evil.example",
            "localhost:9103@evil.example",
            "[::1]x",
            "",
        ] {
            assert!(!authority_is_loopback(bad), "{bad}");
        }
    }

    #[test]
    fn origin_must_be_local() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "localhost:9103".parse().unwrap());
        assert!(headers_are_local(&h));
        h.insert(header::ORIGIN, "http://localhost:3003".parse().unwrap());
        assert!(headers_are_local(&h));
        h.insert(header::ORIGIN, "https://evil.example".parse().unwrap());
        assert!(!headers_are_local(&h));
        h.insert(header::ORIGIN, "null".parse().unwrap());
        assert!(!headers_are_local(&h));
        h.remove(header::ORIGIN);
        h.insert(header::HOST, "attacker.example:9103".parse().unwrap());
        assert!(!headers_are_local(&h));
    }

    #[test]
    fn mapped_loopback_peer() {
        assert!(is_loopback("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_loopback("::ffff:10.0.0.1".parse().unwrap()));
        assert!(!is_loopback("10.0.0.1".parse().unwrap()));
    }
}
