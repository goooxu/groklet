//! Minimal JWT payload helper (no signature verification; OAuth/OIDC removed).

#![allow(dead_code, unused_variables)]

use base64::Engine as _;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;

#[derive(Deserialize)]
struct Claims {
    exp: Option<i64>,
    sub: Option<String>,
}

fn decode_payload(token: &str) -> Option<Claims> {
    let payload_b64 = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload_b64)
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn parse_jwt_expiration(token: &str) -> Option<DateTime<Utc>> {
    let exp = decode_payload(token)?.exp?;
    DateTime::from_timestamp(exp, 0)
}

pub fn parse_jwt_subject(token: &str) -> Option<String> {
    decode_payload(token)?.sub
}

pub fn is_jwt_expired_or_near(token: &str, threshold: Duration) -> bool {
    let Some(exp) = parse_jwt_expiration(token) else {
        return false;
    };
    Utc::now() + threshold >= exp
}
