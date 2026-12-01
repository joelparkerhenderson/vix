//! The blocking network layer (feature `net`): token fetch and request
//! execution over `vix-http-client`. Call from a background thread.
//!
//! Nothing here logs, caches or persists anything: a token lives only for the
//! duration of one [`execute`] call, and error values carry no URL or body.
//!
//! The functions take the environment as a lookup closure (`env`) rather than
//! reading `std::env` directly, which keeps credential resolution testable and
//! lets the host decide what is visible. Spec: `crates/vix-fhir/spec/index.md`.

use vix_http_client::{Request, Response, Timeouts, rest, send_response, send_response_capped};

pub use vix_http_client::{BodyState, CappedResponse};

use crate::{BuiltRequest, FhirError, Profile, Secret, parse_token_response};

/// Fetch an access token with the client-credentials grant, when the profile
/// asks for one. `None` for the other authentication schemes.
///
/// # Errors
/// [`FhirError::EnvMissing`] for an unset credential variable,
/// [`FhirError::Transport`] when the token endpoint cannot be reached, and
/// [`FhirError::BadTokenResponse`] when its reply holds no token.
pub fn fetch_token(
    profile: &Profile,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Secret>, FhirError> {
    let Some(tr) = profile.token_request(env)? else {
        return Ok(None);
    };
    // Build the Basic header from the raw `id:secret` pair; `encode_basic_auth`
    // below base64-encodes it in place, so the plain pair never goes on the wire.
    let mut req = Request {
        method: "POST".to_string(),
        url: tr.url.clone(),
        headers: vec![
            (
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            ),
            ("Accept".to_string(), "application/json".to_string()),
            (
                "Authorization".to_string(),
                format!("Basic {}:{}", tr.client_id, tr.client_secret.expose()),
            ),
        ],
        body: tr.form_body(),
    };
    rest::encode_basic_auth(&mut req);
    let resp = send_response(&req).map_err(|_| FhirError::Transport)?;
    if !(200..300).contains(&resp.status) {
        return Err(FhirError::BadTokenResponse);
    }
    parse_token_response(&resp.body).map(Some)
}

/// Perform `built` against the profile's server, authenticating as the profile
/// says. An HTTP error *status* is returned as `Ok` (it carries an
/// `OperationOutcome` worth showing).
///
/// # Errors
/// Any error of [`fetch_token`] / [`Profile::bearer`], and
/// [`FhirError::Transport`] when the server cannot be reached.
pub fn execute(
    profile: &Profile,
    built: &BuiltRequest,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Response, FhirError> {
    let req = authorized(profile, built, env)?;
    send_response(&req).map_err(|_| FhirError::Transport)
}

/// [`execute`], reading at most `max_body` bytes of the reply and saying
/// whether the body is whole (T814): a reply that is too large, cut short or
/// not UTF-8 comes back as `Ok` with that [`vix_http_client::BodyState`], so
/// the host can show it as its own result instead of a parse failure. The App
/// passes [`crate::MAX_REPLY_BYTES`].
///
/// # Errors
/// As [`execute`].
pub fn execute_capped(
    profile: &Profile,
    built: &BuiltRequest,
    env: &dyn Fn(&str) -> Option<String>,
    max_body: u64,
) -> Result<CappedResponse, FhirError> {
    let req = authorized(profile, built, env)?;
    send_response_capped(&req, Timeouts::DEFAULT, max_body).map_err(|_| FhirError::Transport)
}

/// `built` as a wire request, with the profile's credential attached.
fn authorized(
    profile: &Profile,
    built: &BuiltRequest,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Request, FhirError> {
    // A statically configured bearer token wins; otherwise fall back to the
    // client-credentials grant (which is `None` for schemes needing no token).
    let token = match profile.bearer(env)? {
        Some(t) => Some(t),
        None => fetch_token(profile, env)?,
    };
    let mut headers = built
        .headers
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<Vec<_>>();
    // The token is appended last and only here, so it exists in memory just for
    // this one request.
    if let Some(t) = token {
        headers.push((
            "Authorization".to_string(),
            format!("Bearer {}", t.expose()),
        ));
    }
    Ok(Request {
        method: built.method.to_string(),
        url: built.url.clone(),
        headers,
        body: built.body.clone(),
    })
}
