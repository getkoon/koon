//! Connecting Linear and Jira, read-only: where to create a key, storing it in the
//! system keychain, the filter of this workspace, disconnecting. The CLI and the
//! interface share these, so a tracker connects the same way from both.

use anyhow::{Context as _, Result};

use crate::context::Context;
use crate::settings::Settings;
use crate::trackers::{Provider, secrets, sync};

/// The page where a person creates the key a tracker asks for.
pub fn key_page(provider: Provider) -> &'static str {
    match provider {
        Provider::Linear => "https://linear.app/settings/account/security",
        Provider::Jira => "https://id.atlassian.com/manage-profile/security/api-tokens",
    }
}

/// What the person types to connect, besides the key.
pub fn needs(provider: Provider) -> &'static [&'static str] {
    match provider {
        Provider::Linear => &[],
        Provider::Jira => &["Site (acme.atlassian.net)", "E-mail of the account"],
    }
}

fn save(ctx: &mut Context, settings: Settings) -> Result<()> {
    settings.save(&Settings::path()?)?;
    ctx.settings = settings;
    Ok(())
}

/// Stores the key in the keychain and marks the tracker connected. `fields` are what
/// `needs` asked for, in order. The caller syncs afterwards.
pub fn connect(
    ctx: &mut Context,
    provider: Provider,
    fields: &[String],
    token: &str,
) -> Result<()> {
    let token = token.trim();
    anyhow::ensure!(!token.is_empty(), "no key given");
    match provider {
        Provider::Linear => {
            secrets::set(provider, "", token).context("key not stored in the keychain")?;
            let settings = Settings {
                linear: true,
                ..ctx.settings.clone()
            };
            save(ctx, settings)
        }
        Provider::Jira => {
            let site =
                crate::trackers::jira::normalize_site(fields.first().map_or("", String::as_str));
            let email = fields.get(1).map_or("", String::as_str).trim().to_string();
            anyhow::ensure!(
                !site.is_empty() && !email.is_empty(),
                "a site and an e-mail are needed"
            );
            let detail = sync::jira_detail(&site, &email);
            secrets::set(provider, &detail, token).context("key not stored in the keychain")?;
            let settings = Settings {
                jira_site: Some(site),
                jira_email: Some(email),
                ..ctx.settings.clone()
            };
            save(ctx, settings)
        }
    }
}

/// Marks the tracker disconnected and removes its key from the keychain.
pub fn disconnect(ctx: &mut Context, provider: Provider) -> Result<()> {
    let detail = sync::sources(&ctx.settings, &ctx.workspace.root, None)
        .into_iter()
        .find(|s| s.provider() == provider)
        .map(|s| s.secret_detail())
        .unwrap_or_default();
    let settings = match provider {
        Provider::Linear => Settings {
            linear: false,
            ..ctx.settings.clone()
        },
        // The e-mail stays: it is offered again on the next connection.
        Provider::Jira => Settings {
            jira_site: None,
            ..ctx.settings.clone()
        },
    };
    save(ctx, settings)?;
    secrets::delete(provider, &detail)
        .context("key not removed: remove it with the system keychain app")
}

/// The part of a tracker this workspace looks at (a Linear team, a Jira project);
/// `None` or blank is everything assigned to the person. Returns what was kept.
pub fn filter(
    ctx: &mut Context,
    provider: Provider,
    value: Option<&str>,
) -> Result<Option<String>> {
    let value = value
        .map(|v| v.trim().to_uppercase())
        .filter(|v| !v.is_empty());
    let mut ws = ctx.settings.workspace(&ctx.workspace.root);
    match provider {
        Provider::Linear => ws.linear_team.clone_from(&value),
        Provider::Jira => ws.jira_project.clone_from(&value),
    }
    let settings = ctx.settings.with_workspace(&ctx.workspace.root, ws);
    save(ctx, settings)?;
    Ok(value)
}

/// The filter of this workspace for a tracker.
pub fn current_filter(ctx: &Context, provider: Provider) -> Option<String> {
    let ws = ctx.settings.workspace(&ctx.workspace.root);
    match provider {
        Provider::Linear => ws.linear_team,
        Provider::Jira => ws.jira_project,
    }
}
