use axum::{
    body::Body,
    http::{self, Request},
    middleware::Next,
    response::Response,
};

use crate::error::{Error, Result};

/// Middleware function that requires authentication.
///
/// This function checks the `Authorization` header of the request for a valid API secret key.
/// If the header is not present or the secret key is incorrect, it returns a `Unauthorized` error.
/// Otherwise, it calls the next middleware in the chain.
///
/// # Arguments
///
/// * `req` - The incoming request.
/// * `next` - The next middleware in the chain.
///
/// # Returns
///
/// A `Result` containing the response from the next middleware in the chain, or a `Unauthorized` error.
pub async fn require_auth(req: Request<Body>, next: Next) -> Result<Response> {
    // Get the `Authorization` header from the request
    let auth_header = req
        .headers()
        .get(http::header::AUTHORIZATION)
        .and_then(|header| header.to_str().ok())
        .unwrap_or("");

    // Get the API secret key from the environment variable, or use a default value if not set
    let secret = option_env!("API_SECRET_KEY").unwrap_or("secret");

    // Check if the `Authorization` header matches the secret key
    if auth_header != secret {
        // If not, return a `Unauthorized` error
        return Err(Error::Unauthorized);
    }

    // If the `Authorization` header is correct, call the next middleware in the chain
    Ok(next.run(req).await)
}

/// Returns the configured API secret key, preferring the runtime environment over the
/// value baked in at build time. Unlike `require_auth`, there is no fallback value:
/// when no key is configured this returns `None` and callers must refuse the request.
fn configured_secret() -> Option<String> {
    std::env::var("API_SECRET_KEY")
        .ok()
        .or_else(|| option_env!("API_SECRET_KEY").map(str::to_string))
        .filter(|s| !s.is_empty())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// True only when an API secret key is configured and the request's `Authorization`
/// header carries it (either bare or as `Bearer <key>`).
pub fn has_configured_secret(headers: &http::HeaderMap) -> bool {
    let Some(secret) = configured_secret() else {
        return false;
    };
    let Some(value) = headers
        .get(http::header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
    else {
        return false;
    };
    let presented = value.strip_prefix("Bearer ").unwrap_or(value);
    constant_time_eq(presented.as_bytes(), secret.as_bytes())
}

/// Middleware for routes that change security-relevant state such as audit logging.
/// Fails closed: requests are rejected when no API secret key is configured.
pub async fn require_configured_auth(req: Request<Body>, next: Next) -> Result<Response> {
    if !has_configured_secret(req.headers()) {
        return Err(Error::Unauthorized);
    }
    Ok(next.run(req).await)
}
