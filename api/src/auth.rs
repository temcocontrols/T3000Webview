use axum::{
    body::Body,
    http::{self, Request},
    middleware::Next,
    response::Response,
};

use crate::error::{Error, Result};

/// Name of the runtime environment variable holding the local API key.
const API_SECRET_ENV: &str = "API_SECRET_KEY";

/// Middleware function that requires authentication.
///
/// The `Authorization` header must equal the key in the `API_SECRET_KEY`
/// environment variable, read at runtime (it may come from the API's `.env`).
/// When no key is configured every request is refused: there is no built-in
/// default, and the key is never compiled into the server or the web client.
pub async fn require_auth(req: Request<Body>, next: Next) -> Result<Response> {
    let secret = match std::env::var(API_SECRET_ENV) {
        Ok(value) if !value.trim().is_empty() => value,
        _ => return Err(Error::Unauthorized),
    };

    let authorized = match req
        .headers()
        .get(http::header::AUTHORIZATION)
        .and_then(|header| header.to_str().ok())
    {
        Some(provided) => constant_time_eq(provided.as_bytes(), secret.as_bytes()),
        None => false,
    };

    if !authorized {
        return Err(Error::Unauthorized);
    }

    Ok(next.run(req).await)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
