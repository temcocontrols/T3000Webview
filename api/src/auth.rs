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
    if !has_api_key(req.headers()) {
        return Err(Error::Unauthorized);
    }

    // If the `Authorization` header is correct, call the next middleware in the chain
    Ok(next.run(req).await)
}

/// Returns the API secret key: `API_SECRET_KEY` at build time, or the default value if not set.
pub fn api_secret() -> &'static str {
    option_env!("API_SECRET_KEY").unwrap_or("secret")
}

/// Whether the `Authorization` header carries the API secret key.
pub fn has_api_key(headers: &http::HeaderMap) -> bool {
    let auth_header = headers
        .get(http::header::AUTHORIZATION)
        .and_then(|header| header.to_str().ok())
        .unwrap_or("");
    constant_time_eq(auth_header.as_bytes(), api_secret().as_bytes())
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
