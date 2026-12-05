//! A task's place in the Work Graph: every current link, with where it came from and how
//! sure koon is of it.
//!
//! cargo run -p koon-examples --example work_graph -- T-3 [path]

use koon::store::{Entity, EntityKind};

fn main() -> anyhow::Result<()> {
    let task = std::env::args().nth(1).unwrap_or_else(|| "T-1".into());
    let dir = std::env::args().nth(2).unwrap_or_else(|| ".".into());
    let ctx = koon::context::Context::open(std::path::Path::new(&dir))?;
    let id = koon::identity::parse_id(&task, 'T')?;
    for link in ctx.store.links_of(&Entity::new(EntityKind::Task, id))? {
        println!(
            "{}:{} --{}--> {}:{}   [{} · {}]",
            link.from.kind.as_str(),
            link.from.id,
            link.relation.as_str(),
            link.to.kind.as_str(),
            link.to.id,
            link.confidence.as_str(),
            link.source
        );
    }
    Ok(())
}
