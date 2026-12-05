//! Independent Review: another agent reads the diff of a task with fresh eyes. Its
//! review is an opinion — recorded as declared notes — never a verdict on the work.

/// The most of the diff handed over (an agent's prompt is not a file transfer).
const DIFF_BYTES: usize = 60_000;

/// What the reviewing agent is asked, with the diff.
pub fn prompt(task_key: &str, title: &str, diff: &str) -> String {
    let (diff, cut) = if diff.len() > DIFF_BYTES {
        let mut end = DIFF_BYTES;
        while !diff.is_char_boundary(end) {
            end -= 1;
        }
        (&diff[..end], true)
    } else {
        (diff, false)
    };
    let more = if cut {
        "\n(The diff was cut; read the rest with git diff HEAD.)"
    } else {
        ""
    };
    format!(
        "Independent review of {task_key} \"{title}\". Another agent did this work; review it \
         with fresh eyes: bugs, risks, missing tests, unclear code. Your review is an opinion, \
         not a verdict: record each finding with the koon_remember tool (kind: finding), then \
         sum up. Do not change the code.\n\n```diff\n{diff}\n```{more}"
    )
}

#[cfg(test)]
mod tests {
    use super::prompt;

    #[test]
    fn the_prompt_names_the_task_says_opinion_and_carries_the_diff() {
        let text = prompt("T-3", "JDBC types", "+fn scale() {}");
        assert!(
            text.starts_with("Independent review of T-3 \"JDBC types\""),
            "{text}"
        );
        assert!(text.contains("an opinion, not a verdict") && text.contains("kind: finding"));
        assert!(text.contains("```diff\n+fn scale() {}\n```"));
    }

    #[test]
    fn a_huge_diff_is_cut_and_says_so() {
        let text = prompt("T-3", "x", &"+é\n".repeat(40_000));
        assert!(text.len() < 70_000 && text.contains("The diff was cut"));
    }
}
