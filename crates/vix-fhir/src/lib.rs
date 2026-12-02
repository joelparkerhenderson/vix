//! Pure logic for talking to an HL7 FHIR server (T684).
//!
//! Everything here is terminal- and network-independent and unit-tested:
//!
//! - [`Profile`] — a server profile read from `.vix/fhir.json` (base URL plus
//!   how to authenticate). Secrets are never stored in the file: it names the
//!   *environment variables* that hold them.
//! - [`Spec`] / [`BuiltRequest`] — a `Read/Search/Create/Update/Delete/History/
//!   Capabilities` interaction and the HTTP request it becomes.
//! - [`Bundle`] / [`BundlePanel`] — a parsed Bundle (one row per entry, the
//!   `next` paging link) and the list-panel state that browses it.
//! - [`OperationOutcome`] — a server's error report as structured issues.
//!
//! The optional `net` feature adds `net`, the blocking layer that fetches a
//! token and performs a request through `vix-http-client`.
//!
//! # Security posture
//!
//! FHIR traffic can carry protected health information, so the crate is
//! conservative by construction: secrets are held in [`Secret`] (redacted
//! `Debug`, no `Display`), [`FhirError`] messages never include bodies, tokens
//! or (for transport failures) URLs, credentials are only sent over `https` or
//! loopback, and paging links to a foreign origin are refused. Environment
//! variable names read from a project file must start with `FHIR_`.
//!
//! Spec: `crates/vix-fhir/spec/index.md`.
//!
//! # Examples
//! ```
//! use vix_fhir::{classify, Content};
//! assert_eq!(classify(r#"{"resourceType":"Patient"}"#), Ok(Content::Resource("Patient".into())));
//! ```

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

mod bundle;
mod outcome;
mod panel;
mod profile;
mod request;
mod secret;
mod url;
mod version;

#[cfg(feature = "net")]
pub mod net;

pub use bundle::{
    Bundle, Entry, EntryContext, Identifier, PersonName, parse_bundle, parse_bundle_lazy,
};
pub use outcome::{Issue, OperationOutcome, parse_operation_outcome};
pub use panel::BundlePanel;
pub use profile::{Auth, Profile, TokenRequest, parse_token_response};
pub use request::{BuiltRequest, Interaction, Spec, pretty};
pub use secret::Secret;
pub use version::{body_version, etag, is_version_conflict};

/// The largest reply body the App reads, in bytes: 32 MiB (T814).
///
/// About 50,000 laboratory results in a searchset Bundle, which the App
/// shows in under half a second and about 300 MiB of memory on the measured
/// machine; a larger reply is a distinct "too large" result, and the answer is
/// paging (`_count` and the Bundle's `next` link), not a bigger buffer.
/// Measured in `docs/performance/index.md` (§ Large FHIR Bundles, T814).
pub const MAX_REPLY_BYTES: u64 = 32 * 1024 * 1024;

/// The members of the top-level JSON object of `text`, unparsed.
///
/// # Errors
/// [`FhirError::Incomplete`] when the JSON stops before its end,
/// [`FhirError::NotJson`] when it is not JSON, and [`FhirError::NotFhir`]
/// when it is JSON but not an object.
fn top_members(
    text: &str,
) -> Result<std::collections::HashMap<String, &serde_json::value::RawValue>, FhirError> {
    serde_json::from_str(text).map_err(|e| match e.classify() {
        serde_json::error::Category::Eof => FhirError::Incomplete,
        serde_json::error::Category::Data => FhirError::NotFhir,
        serde_json::error::Category::Io | serde_json::error::Category::Syntax => FhirError::NotJson,
    })
}

/// What a FHIR response body holds, by its `resourceType`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// A `Bundle` (search results, history, a transaction response, …).
    Bundle,
    /// An `OperationOutcome` (the server's error or information report).
    OperationOutcome,
    /// Any other resource; holds its `resourceType`.
    Resource(String),
}

/// Why a FHIR operation could not be set up or understood. Messages never
/// include response bodies or secrets, so they are safe to show and log.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FhirError {
    /// The profile file is not valid JSON of the expected shape.
    ProfileSyntax(String),
    /// A profile field is missing or unusable; holds the field name.
    ProfileField(&'static str),
    /// A URL is not `http`/`https`, or carries credentials in its authority.
    BadUrl(String),
    /// An authenticated profile points at plain `http` on a non-loopback host.
    InsecureUrl,
    /// A secret-bearing environment variable name outside the `FHIR_` prefix
    /// (a project file must not be able to name `AWS_SECRET_ACCESS_KEY`).
    EnvNotAllowed(String),
    /// A named environment variable is unset or empty.
    EnvMissing(String),
    /// The command line named no known interaction; holds the word.
    BadInteraction(String),
    /// The resource type is not a FHIR type name (an uppercase letter followed by
    /// ASCII letters/digits, at most 64 characters: `[A-Z][A-Za-z0-9]{0,63}`).
    BadResourceType(String),
    /// The id is not a FHIR id (`[A-Za-z0-9.-]{1,64}`).
    BadId(String),
    /// The interaction needs a resource type.
    MissingType,
    /// The interaction needs a resource id.
    MissingId,
    /// Create/Update needs a resource body.
    MissingBody,
    /// The body is not a JSON object with a `resourceType`.
    BodyNotResource,
    /// The body's `resourceType` differs from the one requested.
    BodyTypeMismatch,
    /// An Update body names a different `id` than the URL.
    BodyIdMismatch,
    /// The text is not JSON.
    NotJson,
    /// The text is JSON that stops before it is complete: a reply cut short
    /// (T814). Distinct from [`FhirError::NotJson`] so a partial response is
    /// never mistaken for an unreadable or empty one.
    Incomplete,
    /// The text is JSON but not a FHIR resource (no `resourceType`).
    NotFhir,
    /// The text is a FHIR resource but not a `Bundle`.
    NotBundle,
    /// The text is a FHIR resource but not an `OperationOutcome`.
    NotOperationOutcome,
    /// A paging link points at a different origin than the profile's server;
    /// following it would send the credential to a third party.
    ForeignLink,
    /// The token endpoint's reply holds no `access_token`.
    BadTokenResponse,
    /// The server could not be reached, so nothing was sent (no detail: URLs
    /// can carry PHI).
    Transport,
    /// The request was sent (or may have been) but no complete reply came
    /// back (T807): the server may have applied a write. Distinct from
    /// [`FhirError::Transport`], where nothing was sent.
    OutcomeUnknown,
}

impl std::fmt::Display for FhirError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ProfileSyntax(why) => write!(f, "invalid FHIR profile: {why}"),
            Self::ProfileField(name) => write!(f, "FHIR profile field missing or invalid: {name}"),
            Self::BadUrl(url) => write!(f, "not an http(s) URL: {url}"),
            Self::InsecureUrl => {
                f.write_str("an authenticated FHIR server must use https (or a loopback host)")
            }
            Self::EnvNotAllowed(name) => {
                write!(f, "environment variable {name} must start with FHIR_")
            }
            Self::EnvMissing(name) => write!(f, "environment variable {name} is not set"),
            Self::BadInteraction(word) => write!(
                f,
                "unknown interaction {word:?} (read, search, create, update, delete, history, capabilities)"
            ),
            Self::BadResourceType(t) => write!(f, "not a FHIR resource type: {t}"),
            Self::BadId(id) => write!(f, "not a FHIR id: {id}"),
            Self::MissingType => f.write_str("this interaction needs a resource type"),
            Self::MissingId => f.write_str("this interaction needs a resource id (Type/id)"),
            Self::MissingBody => f.write_str("this interaction needs a resource body (the buffer)"),
            Self::BodyNotResource => f.write_str("the body is not a JSON FHIR resource"),
            Self::BodyTypeMismatch => {
                f.write_str("the body's resourceType differs from the request")
            }
            Self::BodyIdMismatch => f.write_str("the body's id differs from the request URL"),
            Self::NotJson => f.write_str("not valid JSON"),
            Self::Incomplete => f.write_str("the JSON stops before its end (an incomplete reply)"),
            Self::NotFhir => f.write_str("not a FHIR resource (no resourceType)"),
            Self::NotBundle => f.write_str("not a FHIR Bundle"),
            Self::NotOperationOutcome => f.write_str("not a FHIR OperationOutcome"),
            Self::ForeignLink => f.write_str("paging link points at a different server"),
            Self::BadTokenResponse => f.write_str("the token endpoint returned no access_token"),
            Self::Transport => f.write_str("the server could not be reached; nothing was sent"),
            Self::OutcomeUnknown => f.write_str(
                "the request was sent but no reply arrived; the server may have applied it",
            ),
        }
    }
}

impl std::error::Error for FhirError {}

/// Classify a response body by its `resourceType`.
///
/// Only the top level is parsed (members are left as text), so classifying a
/// large Bundle costs one scan, not a full parse (T814).
///
/// # Errors
/// [`FhirError::NotJson`] when `text` is not JSON, [`FhirError::Incomplete`]
/// when it is JSON that stops before its end, and [`FhirError::NotFhir`] when
/// it has no string `resourceType`.
pub fn classify(text: &str) -> Result<Content, FhirError> {
    let top = top_members(text)?;
    match top
        .get("resourceType")
        .and_then(|r| serde_json::from_str::<String>(r.get()).ok())
        .as_deref()
    {
        Some("Bundle") => Ok(Content::Bundle),
        Some("OperationOutcome") => Ok(Content::OperationOutcome),
        Some(other) => Ok(Content::Resource(other.to_string())),
        None => Err(FhirError::NotFhir),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_by_resource_type() {
        assert_eq!(
            classify(r#"{"resourceType":"Bundle"}"#),
            Ok(Content::Bundle)
        );
        assert_eq!(
            classify(r#"{"resourceType":"OperationOutcome"}"#),
            Ok(Content::OperationOutcome)
        );
        assert_eq!(
            classify(r#"{"resourceType":"Patient"}"#),
            Ok(Content::Resource("Patient".into()))
        );
        assert_eq!(classify("{}"), Err(FhirError::NotFhir));
        assert_eq!(classify("[]"), Err(FhirError::NotFhir));
        assert_eq!(classify(r#"{"resourceType":7}"#), Err(FhirError::NotFhir));
        assert_eq!(classify("nope"), Err(FhirError::NotJson));
        assert_eq!(classify(""), Err(FhirError::Incomplete));
        assert_eq!(
            classify(r#"{"resourceType":"Bundle","entry":[{"#),
            Err(FhirError::Incomplete)
        );
    }

    #[test]
    fn error_display_covers_every_variant() {
        let all = [
            FhirError::ProfileSyntax("bad".into()),
            FhirError::ProfileField("url"),
            FhirError::BadUrl("ftp://x".into()),
            FhirError::InsecureUrl,
            FhirError::EnvNotAllowed("HOME".into()),
            FhirError::EnvMissing("FHIR_TOKEN".into()),
            FhirError::BadInteraction("bogus".into()),
            FhirError::BadResourceType("123".into()),
            FhirError::BadId("bad/id".into()),
            FhirError::MissingType,
            FhirError::MissingId,
            FhirError::MissingBody,
            FhirError::BodyNotResource,
            FhirError::BodyTypeMismatch,
            FhirError::BodyIdMismatch,
            FhirError::NotJson,
            FhirError::Incomplete,
            FhirError::NotFhir,
            FhirError::NotBundle,
            FhirError::NotOperationOutcome,
            FhirError::ForeignLink,
            FhirError::BadTokenResponse,
            FhirError::Transport,
            FhirError::OutcomeUnknown,
        ];
        let texts: Vec<String> = all.iter().map(ToString::to_string).collect();
        for (i, (err, text)) in all.iter().zip(&texts).enumerate() {
            assert!(!text.is_empty(), "{err:?}");
            // No two variants read the same.
            assert!(
                !texts[i + 1..].contains(text),
                "{err:?}: {text:?} is not distinct"
            );
        }
        // A variant that carries a value names it.
        for (i, value) in [
            (0, "bad"),
            (2, "ftp://x"),
            (4, "HOME"),
            (5, "FHIR_TOKEN"),
            (6, "bogus"),
            (7, "123"),
            (8, "bad/id"),
        ] {
            assert!(
                texts[i].contains(value),
                "{:?} omits {value:?}: {}",
                all[i],
                texts[i]
            );
        }
    }
}
