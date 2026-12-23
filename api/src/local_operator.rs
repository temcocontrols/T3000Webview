use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};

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
/// rebinding or a cross-site form post) from riding on a local peer.
///
/// "This machine" is the loopback addresses **and** the PC's own interface
/// addresses, so opening the UI on the host through its LAN address
/// (`http://192.168.1.50:9103`) still counts as local — the peer of such a
/// connection is one of our own addresses, while another PC's peer is its own.
pub async fn require_local_operator(req: Request<Body>, next: Next) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip());

    if !peer.is_some_and(is_host_ip) || !headers_are_local(req.headers()) {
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

/// True when the request comes from the host machine itself — the peer is this
/// machine and `Host` / `Origin` are local. Used by routes that keep a host-only
/// privilege for a folder the local user picked in a native dialog.
pub fn caller_is_host(peer: Option<SocketAddr>, headers: &HeaderMap) -> bool {
    peer.is_some_and(|addr| is_host_ip(addr.ip())) && headers_are_local(headers)
}

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// `127.0.0.1`, `::1` or an address this machine itself holds.
fn is_host_ip(ip: IpAddr) -> bool {
    let ip = normalize(ip);
    if is_loopback(ip) {
        return true;
    }
    own_interface_addrs().iter().any(|own| *own == ip)
}

fn normalize(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        v4 => v4,
    }
}

/// Addresses assigned to this machine.
///
/// Two standard-library sources, both best effort: the routing decision for an
/// unconnected UDP socket (binding the socket sends nothing) gives the primary
/// outbound interface, and resolving the machine name lists the rest.
fn own_interface_addrs() -> Vec<IpAddr> {
    let mut ips: Vec<IpAddr> = Vec::new();

    for (bind, probe) in [("0.0.0.0:0", "8.8.8.8:80"), ("[::]:0", "[2001:4860:4860::8888]:80")] {
        if let Ok(sock) = UdpSocket::bind(bind) {
            if sock.connect(probe).is_ok() {
                if let Ok(local) = sock.local_addr() {
                    ips.push(normalize(local.ip()));
                }
            }
        }
    }

    if let Some(name) = own_host_name() {
        if let Ok(addrs) = (name.as_str(), 0u16).to_socket_addrs() {
            for addr in addrs {
                ips.push(normalize(addr.ip()));
            }
        }
    }

    ips.sort();
    ips.dedup();
    ips
}

fn own_host_name() -> Option<String> {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|name| !name.trim().is_empty())
}

fn headers_are_local(headers: &HeaderMap) -> bool {
    let host = match headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        Some(h) => h,
        None => return false,
    };
    if !authority_is_local(host) {
        return false;
    }

    match headers.get(header::ORIGIN) {
        None => true,
        Some(value) => {
            let Ok(origin) = value.to_str() else { return false };
            let rest = origin
                .strip_prefix("http://")
                .or_else(|| origin.strip_prefix("https://"));
            rest.is_some_and(|authority| !authority.contains('/') && authority_is_local(authority))
        }
    }
}

/// True for `localhost`, this machine's host name, `127.0.0.1` / `[::1]` and
/// any address the machine itself holds — with an optional `:port`.
fn authority_is_local(authority: &str) -> bool {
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
    if let Some(name) = own_host_name() {
        if host.eq_ignore_ascii_case(&name) {
            return true;
        }
    }
    host.parse::<IpAddr>().is_ok_and(is_host_ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_authorities() {
        for ok in ["localhost", "localhost:9103", "LOCALHOST:3003", "127.0.0.1:9103", "[::1]:9103", "[::1]"] {
            assert!(authority_is_local(ok), "{ok}");
        }
        for bad in [
            "203.0.113.7:9103",
            "evil.example:9103",
            "localhost.evil.example",
            "127.0.0.1.evil.example",
            "localhost:9103@evil.example",
            "[::1]x",
            "",
        ] {
            assert!(!authority_is_local(bad), "{bad}");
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

    #[test]
    fn own_interface_addresses_count_as_local() {
        let own = own_interface_addrs();
        for ip in own {
            assert!(is_host_ip(ip), "{ip} should be local");
            assert!(authority_is_local(&format!("{ip}:9103")), "{ip}");
        }
        // A remote address is not.
        assert!(!is_host_ip("203.0.113.7".parse().unwrap()));
    }
}
