//! The `name` and `description` of a Markdown file's YAML front matter (between `---`
//! lines on top), including folded `description: >` blocks.

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Front {
    pub name: Option<String>,
    pub description: Option<String>,
}

pub fn read(text: &str) -> Front {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return Front::default();
    }
    let block: Vec<&str> = lines.take_while(|l| l.trim() != "---").collect();
    Front {
        name: value(&block, "name"),
        description: value(&block, "description"),
    }
}

fn value(block: &[&str], key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    let at = block.iter().position(|l| l.starts_with(&prefix))?;
    let inline = block[at][prefix.len()..].trim();
    let text = if matches!(inline, ">" | "|" | ">-" | "|-" | "") {
        // A folded or literal block: the indented lines that follow.
        block[at + 1..]
            .iter()
            .take_while(|l| l.starts_with([' ', '\t']))
            .map(|l| l.trim())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        inline.trim_matches(['"', '\'']).to_string()
    };
    (!text.is_empty()).then_some(text)
}
