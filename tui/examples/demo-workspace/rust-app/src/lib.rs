//! Word statistics: the library half of the demo workspace's Rust app.
//! `tests/stats.rs` tests it, and `smoke.toml` beside `Cargo.toml` lists
//! what the language smoke expects from it (T902, T903).

/// How many words a text has, and how many characters they hold.
#[derive(Debug, PartialEq, Eq)]
pub struct Summary {
    /// The number of words.
    pub words: usize,
    /// The characters in all the words, whitespace excluded.
    pub letters: usize,
}

/// Summarize `text`, whose words are runs of characters between whitespace.
pub fn summarize(text: &str) -> Summary {
    let lengths: Vec<usize> = text.split_whitespace().map(|w| w.chars().count()).collect();
    // The intentional warning: a variable name that is not snake case.
    let Letters = lengths.iter().sum();
    Summary {
        words: lengths.len(),
        letters: Letters,
    }
}

/// The mean word length, or `None` for a text with no words.
pub fn mean_length(summary: &Summary) -> Option<f64> {
    // TODO: report the median word length too.
    let words = u32::try_from(summary.words).ok()?;
    let letters = u32::try_from(summary.letters).ok()?;
    (words > 0).then(|| f64::from(letters) / f64::from(words))
}
