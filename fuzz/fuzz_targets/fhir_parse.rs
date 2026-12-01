#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = vix_fhir::parse_bundle(text);
        let _ = vix_fhir::parse_operation_outcome(text);
        let _ = vix_fhir::Profile::parse(text);
        let _ = vix_fhir::parse_token_response(text);
        let _ = vix_fhir::Spec::parse_command(text);
    }
});
