#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        let lines: Vec<&str> = s.lines().collect();
        let _ = vix_org::fold_ranges(&lines);
        for line in 0..lines.len().min(16) {
            let _ = vix_org::subtree_range(&lines, line);
            let _ = vix_org::drawer_range(&lines, line);
            let _ = vix_org::promote(s, line);
            let _ = vix_org::demote(s, line);
            let _ = vix_org::cycle_todo(s, line);
        }
    }
});
