// Authorization for /api/t3_device routes that touch panel user records,
// SMTP settings, or send reboot / factory-reset commands to a controller.
//
// The guard classifies the request from its (already prefix-stripped) URI,
// so it also covers the generic table routes (`/:table`, `/export/:table`,
// `/tables?table=`, ...) that can name the USERS or EMAIL_ALARMS tables.

use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::auth::{api_secret, constant_time_eq, has_api_key};

/// Header carrying the separate confirmation key for reboot / factory reset.
pub const ADMIN_KEY_HEADER: &str = "x-t3-device-admin-key";
/// Runtime environment variable holding that key. Unset means the commands are refused.
pub const ADMIN_KEY_ENV: &str = "T3_DEVICE_ADMIN_KEY";

// Any path segment or query value containing one of these (after percent-decoding
// and lowercasing) refers to secret-bearing data.
const SECRET_MARKERS: &[&str] = &["users", "email"];
const CONTROLLER_COMMAND_MARKERS: &[&str] = &["reboot", "reset-defaults"];

#[derive(Debug, PartialEq, Eq)]
enum Access {
    Open,
    ApiKey,
    ApiKeyAndAdminKey,
    Forbidden,
}

pub async fn secret_route_guard(req: Request<Body>, next: Next) -> Response {
    match classify(req.uri().path(), req.uri().query()) {
        Access::Open => next.run(req).await,
        Access::Forbidden => (
            StatusCode::FORBIDDEN,
            "This table is only available through its dedicated endpoint",
        )
            .into_response(),
        Access::ApiKey => {
            if !has_api_key(req.headers()) {
                return (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
            }
            next.run(req).await
        }
        Access::ApiKeyAndAdminKey => {
            if !has_api_key(req.headers()) {
                return (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
            }
            if !has_admin_key(req.headers()) {
                return (
                    StatusCode::FORBIDDEN,
                    "Controller reboot and reset require the device admin key",
                )
                    .into_response();
            }
            next.run(req).await
        }
    }
}

fn has_admin_key(headers: &HeaderMap) -> bool {
    let expected = match std::env::var(ADMIN_KEY_ENV) {
        Ok(v) if !v.is_empty() && v != api_secret() => v,
        _ => return false,
    };
    let supplied = headers
        .get(ADMIN_KEY_HEADER)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    constant_time_eq(supplied.as_bytes(), expected.as_bytes())
}

fn classify(path: &str, query: Option<&str>) -> Access {
    let raw: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    let mut decoded: Vec<String> = raw.iter().map(|s| decode(s, false).to_lowercase()).collect();
    if let Some(q) = query {
        for pair in q.split('&') {
            for part in pair.splitn(2, '=') {
                decoded.push(decode(part, true).to_lowercase());
            }
        }
    }
    let mentions = |markers: &[&str]| {
        decoded
            .iter()
            .any(|s| markers.iter().any(|m| s.contains(m)))
    };

    if mentions(CONTROLLER_COMMAND_MARKERS) {
        return Access::ApiKeyAndAdminKey;
    }
    if !mentions(SECRET_MARKERS) {
        return Access::Open;
    }
    if is_dedicated_secret_route(&raw) {
        Access::ApiKey
    } else {
        Access::Forbidden
    }
}

/// The routes whose handlers withhold stored passwords. Matched on the raw
/// segments exactly as the router matches them.
fn is_dedicated_secret_route(raw: &[&str]) -> bool {
    let is_serial = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match raw {
        ["users", serial] => is_serial(serial),
        ["users", serial, _] => is_serial(serial),
        ["devices", serial, "settings", "email"] => is_serial(serial),
        ["devices", serial, "settings", "email", "refresh"] => is_serial(serial),
        ["devices", serial, "email-alarms"] => is_serial(serial),
        _ => false,
    }
}

fn decode(input: &str, plus_as_space: bool) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| (b as char).to_digit(16);
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push((h * 16 + l) as u8);
                        i += 3;
                        continue;
                    }
                    _ => out.push(b'%'),
                }
            }
            b'+' if plus_as_space => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    let once = String::from_utf8_lossy(&out).into_owned();
    if once != input && once.contains('%') {
        decode(&once, plus_as_space)
    } else {
        once
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_secret_and_command_routes() {
        assert_eq!(classify("/devices", None), Access::Open);
        assert_eq!(classify("/devices/1/settings/network", None), Access::Open);
        assert_eq!(classify("/users/42", None), Access::ApiKey);
        assert_eq!(classify("/users/42/0", None), Access::ApiKey);
        assert_eq!(classify("/devices/42/settings/email", None), Access::ApiKey);
        assert_eq!(classify("/devices/42/email-alarms", None), Access::ApiKey);
        assert_eq!(classify("/USERS", None), Access::Forbidden);
        assert_eq!(classify("/%55SERS", None), Access::Forbidden);
        assert_eq!(classify("/%2555SERS", None), Access::Forbidden);
        assert_eq!(classify("/%75sers/1", None), Access::Forbidden);
        assert_eq!(classify("/main.USERS/count", None), Access::Forbidden);
        assert_eq!(classify("/export/EMAIL_ALARMS", None), Access::Forbidden);
        assert_eq!(classify("/devices/42/table/USERS", None), Access::Forbidden);
        assert_eq!(classify("/tables", Some("table=USERS")), Access::Forbidden);
        assert_eq!(classify("/tables", Some("table=%45MAIL_ALARMS")), Access::Forbidden);
        assert_eq!(classify("/devices/42/reboot", None), Access::ApiKeyAndAdminKey);
        assert_eq!(classify("/devices/42/reset-defaults", None), Access::ApiKeyAndAdminKey);
        assert_eq!(classify("/devices/42/%72eboot", None), Access::ApiKeyAndAdminKey);
    }
}
