//! What the next agent session will be told about this workspace: the resume card.
//!
//! cargo run -p koon-examples --example resume_card -- [path]

fn main() -> anyhow::Result<()> {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let ctx = koon::context::Context::open(std::path::Path::new(&dir))?;
    let scope = ctx.default_scope()?;
    println!("{}", ctx.resume_card(&scope)?);
    Ok(())
}
