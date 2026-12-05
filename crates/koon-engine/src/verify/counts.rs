//! Test counts read from a runner's output, line by line as it streams: cargo test
//! (one summary per test binary, summed), pytest, jest and vitest (one final summary).

/// Passed and total tests seen so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    cargo: Option<(i64, i64)>,
    summary: Option<(i64, i64)>,
}

impl Counts {
    /// Takes one line of output into account.
    pub fn feed(self, line: &str) -> Self {
        if let Some((passed, failed)) = cargo(line) {
            let (p, t) = self.cargo.unwrap_or_default();
            return Self {
                cargo: Some((p + passed, t + passed + failed)),
                ..self
            };
        }
        match summary(line) {
            Some(found) => Self {
                summary: Some(found),
                ..self
            },
            None => self,
        }
    }

    /// `(passed, total)` when the output said, the final summary first.
    pub fn result(self) -> Option<(i64, i64)> {
        self.summary.or(self.cargo).filter(|(_, total)| *total > 0)
    }
}

/// The number right before `word` in `line` (`48 passed` → 48).
fn before(line: &str, word: &str) -> Option<i64> {
    let at = line.find(word)?;
    line[..at]
        .split(|c: char| !c.is_ascii_digit())
        .rfind(|w| !w.is_empty())?
        .parse()
        .ok()
}

/// `test result: ok. 48 passed; 1 failed; 0 ignored`.
fn cargo(line: &str) -> Option<(i64, i64)> {
    let rest = line.trim_start().strip_prefix("test result:")?;
    Some((
        before(rest, " passed")?,
        before(rest, " failed").unwrap_or(0),
    ))
}

/// pytest `== 11 passed, 1 failed in 0.3s ==`, jest `Tests: 1 failed, 11 passed, 12
/// total`, vitest `Tests  11 passed | 1 failed (12)`.
fn summary(line: &str) -> Option<(i64, i64)> {
    let trimmed = line.trim();
    let pytest = trimmed.starts_with('=') && trimmed.contains(" in ");
    let jest_or_vitest = trimmed.starts_with("Tests");
    if !(pytest || jest_or_vitest) {
        return None;
    }
    let passed = before(trimmed, " passed")?;
    let failed = before(trimmed, " failed").unwrap_or(0) + before(trimmed, " error").unwrap_or(0);
    let total = before(trimmed, " total").unwrap_or(passed + failed);
    Some((passed, total))
}

#[cfg(test)]
mod tests {
    use super::Counts;

    fn read(output: &str) -> Option<(i64, i64)> {
        output
            .lines()
            .fold(Counts::default(), Counts::feed)
            .result()
    }

    #[test]
    fn cargo_summaries_are_summed_over_test_binaries() {
        let output = "running 3 tests\ntest result: ok. 3 passed; 0 failed; 0 ignored\n\
                      test result: FAILED. 44 passed; 1 failed; 2 ignored; 0 measured\n";
        assert_eq!(read(output), Some((47, 48)));
    }

    #[test]
    fn pytest_jest_and_vitest_final_summaries_are_read() {
        assert_eq!(
            read("===== 11 passed, 1 failed in 0.31s ====="),
            Some((11, 12))
        );
        assert_eq!(read("== 5 passed in 0.1s =="), Some((5, 5)));
        assert_eq!(
            read("Tests:       1 failed, 11 passed, 12 total"),
            Some((11, 12))
        );
        assert_eq!(read(" Tests  11 passed | 1 failed (12)"), Some((11, 12)));
    }

    #[test]
    fn output_without_counts_has_none() {
        assert_eq!(read("Compiling koon\nFinished dev profile"), None);
        assert_eq!(read("test result: ok. 0 passed; 0 failed"), None);
    }
}
