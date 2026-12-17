//! Guard for destructive maintenance routes (log deletion).
//!
//! The API listens on every interface so LAN clients can use the webview, but
//! wiping on-disk logs must only be possible for the operator sitting at the
//! T3000 host. A request is accepted only when:
//!
//! * the TCP peer recorded by the listener (`ConnectInfo<SocketAddr>`) is a
//!   loopback address — requests with no recorded peer are refused, and
//! * if a browser sent an `Origin` header, that origin is also a loopback
//!   host, so a web page (or a DNS-rebound hostname) opened in a browser on the
//!   host cannot trigger the deletion cross-site.

use std::net::{IpAddr, SocketAddr};

use axum::{
    extract::{ConnectInfo, Request},
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};

pub async fn require_local_operator(req: Request, next: Next) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip());

    if !peer.map(is_loopback_ip).unwrap_or(false) || !origin_is_local(req.headers()) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "success": false,
                "error": "This operation is only available from the T3000 host itself"
            })),
        )
            .into_response();
    }

    next.run(req).await
}

fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.to_ipv4_mapped().map_or(false, |v4| v4.is_loopback()),
    }
}

fn origin_is_local(headers: &HeaderMap) -> bool {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let Some(origin) = origins.next() else {
        return true;
    };
    if origins.next().is_some() {
        return false;
    }
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let Some(rest) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    let host = if let Some(v6) = rest.strip_prefix('[') {
        match v6.split_once(']') {
            Some((addr, tail)) if tail.is_empty() || tail.strip_prefix(':').map_or(false, is_port) => addr,
            _ => return false,
        }
    } else {
        match rest.split_once(':') {
            Some((host, port)) if is_port(port) => host,
            Some(_) => return false,
            None => rest,
        }
    };

    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<IpAddr>().map_or(false, is_loopback_ip)
}

fn is_port(p: &str) -> bool {
    !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn with_origin(value: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::ORIGIN, HeaderValue::from_str(value).unwrap());
        h
    }

    #[test]
    fn loopback_peers() {
        assert!(is_loopback_ip("127.0.0.1".parse().unwrap()));
        assert!(is_loopback_ip("::1".parse().unwrap()));
        assert!(is_loopback_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_loopback_ip("192.168.1.20".parse().unwrap()));
        assert!(!is_loopback_ip("0.0.0.0".parse().unwrap()));
        assert!(!is_loopback_ip("::ffff:10.0.0.5".parse().unwrap()));
    }

    #[test]
    fn origins() {
        assert!(origin_is_local(&HeaderMap::new()));
        for ok in ["http://localhost:9103", "http://127.0.0.1:3003", "http://[::1]:9103", "https://LOCALHOST"] {
            assert!(origin_is_local(&with_origin(ok)), "{ok}");
        }
        for bad in [
            "null",
            "http://evil.example",
            "http://evil.example:9103",
            "http://localhost.evil.example:9103",
            "http://127.0.0.1.evil.example",
            "http://192.168.1.20:9103",
            "http://localhost:9103/x",
            "http://localhost@evil.example",
            "file://",
        ] {
            assert!(!origin_is_local(&with_origin(bad)), "{bad}");
        }
    }
}
