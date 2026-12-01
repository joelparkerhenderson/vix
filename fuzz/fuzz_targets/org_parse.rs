#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        let lines: Vec<&str> = s.lines().collect();
        // Fold ranges are inside the buffer and span at least two lines.
        for (first, last) in vix_org::fold_ranges(&lines) {
            assert!(
                first < last && last < lines.len(),
                "({first}, {last}) of {}",
                lines.len()
            );
        }
        let split: Vec<&str> = s.split('\n').collect();
        for line in 0..lines.len().min(16) {
            if let Some((start, end)) = vix_org::subtree_range(&lines, line) {
                assert!(start == line && end > start && end <= lines.len());
            }
            if let Some((start, end)) = vix_org::drawer_range(&lines, line) {
                assert!(start == line && end > start && end < lines.len());
            }
            // Promoting takes one star off the headline and keeps the line
            // count. (Demoting it back need not restore the text: a promoted
            // headline can adopt its next sibling.)
            if let Some(p) = vix_org::promote(s, line) {
                let after: Vec<&str> = p.split('\n').collect();
                assert_eq!(after.len(), split.len());
                assert_eq!(
                    vix_org::headline_level(after[line]).map(|l| l + 1),
                    vix_org::headline_level(split[line])
                );
            }
            // Demoting keeps the subtree's boundaries, so promoting undoes it.
            if let Some(d) = vix_org::demote(s, line) {
                assert_eq!(d.split('\n').count(), split.len());
                assert_eq!(vix_org::promote(&d, line).as_deref(), Some(s));
            }
            // Cycling a TODO state rewrites that one line only.
            if let Some(c) = vix_org::cycle_todo(s, line) {
                let after: Vec<&str> = c.split('\n').collect();
                assert_eq!(after.len(), split.len());
                for (i, (a, b)) in split.iter().zip(&after).enumerate() {
                    if i != line {
                        assert_eq!(a, b);
                    }
                }
                assert!(vix_org::headline_level(after[line]).is_some());
            }
        }
    }
});
