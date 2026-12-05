//! Where each tracker's token is made and how to connect it, said on the screen where it
//! is needed (people do not read a manual first): the page opens with one key.

use super::Provider;

/// The page where the person creates the token koon asks for.
pub fn token_page(provider: Provider) -> &'static str {
    match provider {
        Provider::Linear => "https://linear.app/settings/account/security",
        Provider::Jira => "https://id.atlassian.com/manage-profile/security/api-tokens",
    }
}

/// What to click on that page, in the tracker's own words.
pub fn token_steps(provider: Provider) -> &'static str {
    match provider {
        Provider::Linear => "Personal API keys → New API key (read access is enough)",
        Provider::Jira => "Create API token, any name, then Copy",
    }
}

/// What the person pastes, in the order koon asks for it.
pub fn asks(provider: Provider) -> &'static str {
    match provider {
        Provider::Linear => "the key",
        Provider::Jira => "your Jira site (any of its pages works), your e-mail, the token",
    }
}

/// The tracker itself, once connected.
pub fn home(provider: Provider, jira_site: Option<&str>) -> String {
    match (provider, jira_site) {
        (Provider::Jira, Some(site)) => format!("https://{}", super::jira::normalize_site(site)),
        (Provider::Jira, None) => "https://start.atlassian.com".to_string(),
        (Provider::Linear, _) => "https://linear.app".to_string(),
    }
}

/// A pasted text made one line: secrets lose every space (a copy often adds a newline),
/// other text keeps single spaces between its lines.
pub fn clean_paste(text: &str, secret: bool) -> String {
    if secret {
        return text.chars().filter(|c| !c.is_whitespace()).collect();
    }
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_loses_every_space_text_keeps_one_line() {
        assert_eq!(clean_paste(" lin_api_X\r\n", true), "lin_api_X");
        assert_eq!(clean_paste("one\n  two \n\n", false), "one two");
    }

    #[test]
    fn home_opens_the_connected_site() {
        assert_eq!(
            home(Provider::Jira, Some("https://acme.atlassian.net/jira")),
            "https://acme.atlassian.net"
        );
        assert_eq!(home(Provider::Linear, None), "https://linear.app");
    }
}
