#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data)
        && let Ok(out) = vix_jwt_tool::decode(s)
    {
        // A decoded token always carries the unverified-signature warning, then
        // its header and payload, and needs at least two dot-separated parts.
        assert!(
            out.starts_with("// WARNING: signature NOT verified"),
            "{out}"
        );
        assert!(
            out.contains("// header\n") && out.contains("\n// payload\n"),
            "{out}"
        );
        assert!(s.trim().split('.').filter(|p| !p.is_empty()).count() >= 2);
        // Decoding is deterministic.
        assert_eq!(vix_jwt_tool::decode(s).ok(), Some(out));
    }
});
