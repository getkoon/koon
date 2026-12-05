//! Shell quoting, the one place koon builds a command line for `sh -c`.

/// `it's` → `'it'\''s'`: one argument whatever it contains.
pub fn shell(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn any_text_stays_one_argument() -> anyhow::Result<()> {
        for text in ["plain", "it's", "a b; rm -rf ~", "$(x) `y` \"z\""] {
            let out = std::process::Command::new("sh")
                .args(["-c", &format!("printf %s {}", super::shell(text))])
                .output()?;
            assert_eq!(String::from_utf8_lossy(&out.stdout), text);
        }
        Ok(())
    }
}
