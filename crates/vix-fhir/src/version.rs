//! Resource versions for version-aware updates (T807).
//!
//! FHIR R4 servers that support versioned updates name a resource's version
//! in the `ETag` response header (`W/"3"`) and in `meta.versionId`; an update
//! that sends `If-Match` with that tag is applied only if the resource is
//! still at that version, and a stale tag is refused with `412 Precondition
//! Failed` (or `409 Conflict`). See [FHIR R4 RESTful API, concurrency
//! management](https://hl7.org/fhir/R4/http.html#concurrency). Spec:
//! `crates/vix-fhir/spec/index.md` (§ Writes).

use crate::request::valid_id;

/// The longest `ETag` value kept, in bytes; a longer one is ignored.
const MAX_ETAG: usize = 256;

/// The response's `ETag` header (name matched without regard to case), as
/// sent, when it is a usable header value: non-empty, at most 256 bytes, and
/// only visible ASCII (so it can be sent back in `If-Match` unchanged and
/// cannot smuggle a line break into a request).
///
/// # Examples
/// ```
/// let headers = vec![("etag".to_string(), " W/\"3\" ".to_string())];
/// assert_eq!(vix_fhir::etag(&headers).as_deref(), Some("W/\"3\""));
/// ```
#[must_use]
pub fn etag(headers: &[(String, String)]) -> Option<String> {
    let (_, value) = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("etag"))?;
    let value = value.trim();
    let usable = !value.is_empty()
        && value.len() <= MAX_ETAG
        && value.bytes().all(|b| b.is_ascii_graphic() || b == b' ');
    usable.then(|| value.to_string())
}

/// The version a resource's text says it is at, as an `If-Match` tag:
/// `meta.versionId` written as the weak `ETag` FHIR servers send
/// (`W/"<versionId>"`). `None` when the text is not a JSON object, has no
/// string `meta.versionId`, or the version is not a FHIR id
/// (`[A-Za-z0-9.-]{1,64}`).
///
/// # Examples
/// ```
/// let body = r#"{"resourceType":"Patient","id":"7","meta":{"versionId":"3"}}"#;
/// assert_eq!(vix_fhir::body_version(body).as_deref(), Some("W/\"3\""));
/// assert_eq!(vix_fhir::body_version(r#"{"resourceType":"Patient"}"#), None);
/// ```
#[must_use]
pub fn body_version(body: &str) -> Option<String> {
    let top = crate::top_members(body).ok()?;
    let meta: serde_json::Value = serde_json::from_str(top.get("meta")?.get()).ok()?;
    let id = meta.get("versionId")?.as_str()?;
    valid_id(id).then(|| format!("W/\"{id}\""))
}

/// Whether `status` is a server's answer that the write conflicts with the
/// resource's current version: `412 Precondition Failed` (the `If-Match`
/// version is stale) or `409 Conflict`.
#[must_use]
pub fn is_version_conflict(status: u16) -> bool {
    matches!(status, 409 | 412)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    #[test]
    fn etag_is_read_from_the_headers_whatever_their_case() {
        for name in ["ETag", "etag", "ETAG"] {
            let h = headers(&[("Content-Type", "x"), (name, "W/\"12\"")]);
            assert_eq!(etag(&h).as_deref(), Some("W/\"12\""), "{name}");
        }
        assert_eq!(etag(&headers(&[("Content-Type", "x")])), None);
        assert_eq!(etag(&headers(&[("ETag", "  ")])), None);
        assert_eq!(etag(&headers(&[("ETag", "W/\"1\"\r\nX: y")])), None);
        assert_eq!(etag(&headers(&[("ETag", "W/\"é\"")])), None);
        let long = format!("\"{}\"", "a".repeat(MAX_ETAG));
        assert_eq!(etag(&headers(&[("ETag", &long)])), None);
        assert_eq!(
            etag(&headers(&[("ETag", "\"abc\"")])).as_deref(),
            Some("\"abc\"")
        );
    }

    #[test]
    fn body_version_reads_meta_version_id() {
        assert_eq!(
            body_version(r#"{"resourceType":"Patient","meta":{"versionId":"a.1-b"}}"#).as_deref(),
            Some("W/\"a.1-b\"")
        );
        for body in [
            r#"{"resourceType":"Patient"}"#,
            r#"{"resourceType":"Patient","meta":{}}"#,
            r#"{"resourceType":"Patient","meta":{"versionId":3}}"#,
            r#"{"resourceType":"Patient","meta":{"versionId":"x\"y"}}"#,
            r#"{"resourceType":"Patient","meta":{"versionId":""}}"#,
            r#"{"resourceType":"Patient","meta":"3"}"#,
            "not json",
            "[]",
        ] {
            assert_eq!(body_version(body), None, "{body}");
        }
    }

    #[test]
    fn conflicts_are_409_and_412() {
        assert!(is_version_conflict(412));
        assert!(is_version_conflict(409));
        for status in [200, 201, 204, 400, 404, 422, 500] {
            assert!(!is_version_conflict(status), "{status}");
        }
    }
}
