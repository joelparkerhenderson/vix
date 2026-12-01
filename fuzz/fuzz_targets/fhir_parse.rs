#![no_main]
use libfuzzer_sys::fuzz_target;
use vix_fhir::{FhirError, Profile, Spec};

const BASE: &str = "https://f.example/r4";

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let json: Option<serde_json::Value> = serde_json::from_str(text).ok();

    // A bundle parses exactly when the text is JSON whose resourceType is
    // Bundle, and keeps one entry per element of its `entry` array.
    match vix_fhir::parse_bundle(text) {
        Ok(bundle) => {
            let v = json.as_ref().expect("a parsed bundle was JSON");
            assert_eq!(v["resourceType"], "Bundle");
            let n = v
                .get("entry")
                .and_then(serde_json::Value::as_array)
                .map_or(0, Vec::len);
            assert_eq!(bundle.entries.len(), n);
            assert_eq!(
                bundle.total,
                v.get("total").and_then(serde_json::Value::as_u64)
            );
            // The lazy read (T814) gives the same rows, resources left as text.
            let lazy = vix_fhir::parse_bundle_lazy(text).expect("lazy agrees");
            assert_eq!(lazy.entries.len(), n);
            for (l, e) in lazy.entries.iter().zip(&bundle.entries) {
                assert_eq!(l.reference(), e.reference());
                assert_eq!(l.summary, e.summary);
                // T815: names, identifiers and source read the same both ways.
                assert_eq!(l.context(), e.context());
                assert!(l.resource.is_null());
            }
        }
        // Not JSON, or JSON that stops early (T814): never a parsed value.
        Err(FhirError::NotJson | FhirError::Incomplete) => assert!(json.is_none()),
        Err(_) => assert!(json.is_some()),
    }
    if json.is_none() {
        assert!(vix_fhir::parse_operation_outcome(text).is_err());
    }
    // Pretty-printing changes only whitespace: it parses to the same value.
    match vix_fhir::pretty(text) {
        Ok(p) => {
            let back: serde_json::Value = serde_json::from_str(&p).expect("pretty output is JSON");
            assert_eq!(Some(back), json);
        }
        Err(_) => assert!(json.is_none()),
    }

    // A parsed profile's base has no trailing slash and accepts its own links,
    // but never a link on another origin (where the credential must not go).
    if let Ok(profile) = Profile::parse(text) {
        assert!(!profile.base_url.ends_with('/'));
        let own = format!("{}/Patient?page=2", profile.base_url);
        assert!(profile.link_request(&own).is_ok(), "{own}");
        assert!(profile.link_request("https://evil.invalid/x").is_err());
    }
    let _ = vix_fhir::parse_token_response(text);

    // Whatever command parses builds a request that stays under the profile's
    // base: ids and types are path-safe and parameters are percent-encoded.
    if let Ok(spec) = Spec::parse_command(text) {
        let profile = Profile::parse(&format!("{{\"base_url\":\"{BASE}\"}}")).unwrap();
        if let Ok(req) = spec.build(&profile) {
            let rest = req.url.strip_prefix(BASE).expect("url leaves the base");
            assert!(rest.starts_with('/'), "{}", req.url);
            assert!(
                !rest.contains(['#', ' ', '\n', '\r', '\t']) && !rest.contains(".."),
                "{}",
                req.url
            );
            assert!(profile.link_request(&req.url).is_ok());
        }
    }
});
