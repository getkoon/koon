//! An agent's claim that the work is done ("all tests pass", "c'est fait"), read from its
//! last message when it stops. A claim is recorded as declared evidence: it makes a task
//! Claimed, never Verified.

/// Words that claim the work is done or proven, in English and in French.
const CLAIMS: [&str; 15] = [
    "all tests pass",
    "tests pass",
    "tests are passing",
    "all checks pass",
    "build passes",
    "everything works",
    "is complete",
    "is done",
    "it's done",
    "is implemented",
    "tous les tests passent",
    "les tests passent",
    "c'est fait",
    "tout fonctionne",
    "est terminé",
];

/// Cells of the claim kept as the evidence label.
const LABEL_CELLS: usize = 80;

/// The sentence of `message` that claims the work is done, if one does.
pub fn claim(message: &str) -> Option<String> {
    message
        .split(['.', '!', '\n'])
        .map(str::trim)
        .find(|sentence| {
            let lower = sentence.to_lowercase();
            CLAIMS.iter().any(|c| lower.contains(c)) && !negated(&lower)
        })
        .map(|sentence| koon_engine::fit::line(sentence, LABEL_CELLS))
}

/// "not all tests pass", "tests do not pass yet": not a claim.
fn negated(sentence: &str) -> bool {
    ["not ", "n't ", "ne ", " pas "]
        .iter()
        .any(|w| sentence.contains(w))
}

#[cfg(test)]
mod tests {
    use super::claim;

    #[test]
    fn a_done_or_passing_sentence_is_a_claim() {
        let message = "I refactored the parser. All tests pass and clippy is clean.\nNext: docs.";
        assert_eq!(
            claim(message).as_deref(),
            Some("All tests pass and clippy is clean")
        );
        assert!(claim("C'est fait, tous les tests passent").is_some());
    }

    #[test]
    fn plain_progress_and_negations_are_not_claims() {
        assert_eq!(
            claim("I read the parser and will change the mapping next"),
            None
        );
        assert_eq!(claim("Not all tests pass yet: two fail on Oracle"), None);
        assert_eq!(claim("Les tests ne passent pas encore"), None);
    }
}
