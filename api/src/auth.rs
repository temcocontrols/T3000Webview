use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    net::{IpAddr, SocketAddr},
    path::PathBuf,
};

use aes_gcm::aead::{rand_core::RngCore, OsRng};
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{self, header, HeaderMap, Request},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use once_cell::sync::OnceCell;

use crate::{
    error::{Error, Result},
    utils::DATABASE_URL,
};

const SECRET_FILE_NAME: &str = "webview_api_secret.key";
const SECRET_BYTES: usize = 32;

static INSTALLATION_SECRET: OnceCell<String> = OnceCell::new();

/// Directory that holds the per-installation secret: the folder of the webview
/// SQLite database, so the secret lives with this installation's data and never
/// inside the published binary.
fn secret_path() -> PathBuf {
    let db_path = DATABASE_URL
        .strip_prefix("sqlite://")
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("");
    let dir = PathBuf::from(db_path)
        .parent()
        .map(|p| p.to_path_buf())
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("Database"));
    dir.join(SECRET_FILE_NAME)
}

fn generate_secret() -> String {
    let mut buf = [0u8; SECRET_BYTES];
    OsRng.fill_bytes(&mut buf);
    buf.iter().map(|b| format!("{:02x}", b)).collect()
}

fn is_valid_secret(value: &str) -> bool {
    value.len() == SECRET_BYTES * 2 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn write_new_secret(path: &PathBuf, truncate_existing: bool) -> std::io::Result<String> {
    let secret = generate_secret();
    let mut options = OpenOptions::new();
    options.write(true);
    if truncate_existing {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(secret.as_bytes())?;
    file.sync_all()?;
    Ok(secret)
}

fn load_or_create_secret() -> std::io::Result<String> {
    let path = secret_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    match write_new_secret(&path, false) {
        Ok(secret) => Ok(secret),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            let stored = fs::read_to_string(&path)?;
            let stored = stored.trim();
            if is_valid_secret(stored) {
                Ok(stored.to_string())
            } else {
                write_new_secret(&path, true)
            }
        }
        Err(error) => Err(error),
    }
}

/// Returns the random secret generated for this installation on first use.
pub fn installation_secret() -> Result<&'static str> {
    INSTALLATION_SECRET
        .get_or_try_init(load_or_create_secret)
        .map(|s| s.as_str())
        .map_err(|error| Error::ServerError(format!("API secret unavailable: {error}")))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Middleware function that requires authentication.
///
/// The `Authorization` header must equal the per-installation secret returned by
/// [`installation_secret`]. Any other value, or a missing header, is `Unauthorized`.
pub async fn require_auth(req: Request<Body>, next: Next) -> Result<Response> {
    let auth_header = req
        .headers()
        .get(http::header::AUTHORIZATION)
        .and_then(|header| header.to_str().ok())
        .unwrap_or("");

    let secret = match installation_secret() {
        Ok(secret) => secret,
        Err(_) => return Err(Error::Unauthorized),
    };

    if auth_header.is_empty() || !constant_time_eq(auth_header.as_bytes(), secret.as_bytes()) {
        return Err(Error::Unauthorized);
    }

    Ok(next.run(req).await)
}

fn is_loopback_host(host: &str) -> bool {
    let host = host.trim();
    let name = if let Some(rest) = host.strip_prefix('[') {
        match rest.split_once(']') {
            Some((inner, _)) => inner,
            None => return false,
        }
    } else {
        host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host)
    };
    if name.eq_ignore_ascii_case("localhost") {
        return true;
    }
    name.parse::<IpAddr>().map(|ip| ip.is_loopback()).unwrap_or(false)
}

fn is_loopback_origin(origin: &str) -> bool {
    let rest = match origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    {
        Some(rest) => rest,
        None => return false,
    };
    !rest.contains('/') && is_loopback_host(rest)
}

/// Hands the per-installation secret to the bundled UI running on this machine.
///
/// Only answers a loopback peer that addressed the service by a loopback host
/// name (so DNS rebinding cannot reach it), and refuses requests whose `Origin`
/// is a non-loopback site, so other web pages cannot read the secret.
pub async fn local_token(req: Request<Body>) -> Result<Response> {
    let peer_is_loopback = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip().is_loopback())
        .unwrap_or(false);
    if !peer_is_loopback || !local_request_headers_ok(req.headers()) {
        return Err(Error::Unauthorized);
    }

    let secret = installation_secret()?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({ "token": secret })),
    )
        .into_response())
}

fn local_request_headers_ok(headers: &HeaderMap) -> bool {
    let host_ok = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(is_loopback_host)
        .unwrap_or(false);
    let origin_ok = match headers.get(header::ORIGIN) {
        None => true,
        Some(value) => value.to_str().map(is_loopback_origin).unwrap_or(false),
    };
    host_ok && origin_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_hosts() {
        assert!(is_loopback_host("localhost:9103"));
        assert!(is_loopback_host("127.0.0.1:9103"));
        assert!(is_loopback_host("[::1]:9103"));
        assert!(!is_loopback_host("192.168.1.10:9103"));
        assert!(!is_loopback_host("attacker.example:9103"));
        assert!(!is_loopback_host("localhost.attacker.example"));
    }

    #[test]
    fn loopback_origins() {
        assert!(is_loopback_origin("http://localhost:3003"));
        assert!(is_loopback_origin("http://127.0.0.1:9103"));
        assert!(!is_loopback_origin("https://attacker.example"));
        assert!(!is_loopback_origin("null"));
        assert!(!is_loopback_origin("http://localhost.attacker.example"));
    }

    #[test]
    fn generated_secrets_are_random_hex() {
        let a = generate_secret();
        let b = generate_secret();
        assert!(is_valid_secret(&a));
        assert_ne!(a, b);
    }
}
