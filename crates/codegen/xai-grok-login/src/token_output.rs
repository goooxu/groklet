//! Shared parser for an auth command's stdout.
//!
//! [`super::external_auth`] (session auth) and [`super::auth_provider`] (the per-model provider mint) each run a command that prints a bearer token.
//! Both parse the command's stdout here.

#[derive(serde::Deserialize)]
pub struct ExternalAuthOutput {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
    /// An xAI issuer marks the credential as first-party (see [`crate::GrokAuth::is_xai_auth`]).
    #[serde(default)]
    pub issuer: Option<String>,
}

/// A bearer must be a single line: reject control characters (including an interior newline) so a malformed token can never reach an HTTP header.
/// Failing here is clearer than relying on the HTTP layer to reject it later.
fn reject_control_chars(token: &str) -> anyhow::Result<()> {
    if token.contains(char::is_control) {
        anyhow::bail!("token contains control characters");
    }
    Ok(())
}

/// `now + secs`, or `None` on overflow.
pub fn expiry_after_seconds(secs: u64) -> Option<chrono::DateTime<chrono::Utc>> {
    let secs = i64::try_from(secs).ok()?;
    chrono::Utc::now().checked_add_signed(chrono::Duration::try_seconds(secs)?)
}

pub struct ParsedTokenOutput {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<chrono::DateTime<chrono::Utc>>,
    pub issuer: Option<String>,
}

/// Accepts a bare token or JSON `{access_token, expires_in, issuer, ...}`.
/// A non-zero exit, non-UTF-8 or empty stdout, an empty `access_token`, or JSON-object output that is not a valid token payload are all errors.
/// A malformed mint fails closed instead of putting garbage on the wire.
pub fn parse_token_output(output: &std::process::Output) -> anyhow::Result<ParsedTokenOutput> {
    if !output.status.success() {
        anyhow::bail!("exited with {}", output.status);
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| anyhow::anyhow!("produced non-UTF-8 output on stdout"))?
        .trim();
    if stdout.is_empty() {
        anyhow::bail!("produced no output on stdout");
    }

    // Output that starts with `{` is meant to be a token payload: require it to parse and carry a non-empty access_token
    // Anything else is a bare token, since JWTs and opaque tokens never start with `{`
    // This way an error object like `{"error":"expired"}` can never be mistaken for a bearer
    if stdout.starts_with('{') {
        let parsed: ExternalAuthOutput = serde_json::from_str(stdout)
            .map_err(|e| anyhow::anyhow!("produced JSON that is not a token payload: {e}"))?;
        let access_token = parsed.access_token.trim().to_owned();
        if access_token.is_empty() {
            anyhow::bail!("produced JSON with an empty access_token");
        }
        reject_control_chars(&access_token)?;
        tracing::debug!(
            has_refresh_token = parsed.refresh_token.is_some(),
            expires_in = ?parsed.expires_in,
            issuer = ?parsed.issuer,
            "auth: parsed external provider output as JSON"
        );
        return Ok(ParsedTokenOutput {
            access_token,
            refresh_token: parsed.refresh_token,
            expires_at: parsed.expires_in.and_then(expiry_after_seconds),
            issuer: parsed
                .issuer
                .map(|i| i.trim().to_owned())
                .filter(|i| !i.is_empty()),
        });
    }

    reject_control_chars(stdout)?;
    tracing::debug!(
        stdout_len = stdout.len(),
        "auth: treating output as bare token"
    );
    Ok(ParsedTokenOutput {
        access_token: stdout.to_owned(),
        refresh_token: None,
        expires_at: None,
        issuer: None,
    })
}

