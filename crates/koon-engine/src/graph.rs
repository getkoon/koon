//! Work Graph queries: what is related to a thing of the work, how and how surely — over
//! the current links (replaced ones are history). Pure: the links are loaded with the data.

use crate::store::{Entity, Link};

/// A link seen from one entity: the other end, and how far it is (1 or 2 hops).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Neighbour<'a> {
    pub link: &'a Link,
    /// The entity at the other end of the link.
    pub other: &'a Entity,
    pub hops: u8,
}

/// The current links of `entity` and, with `hops` 2, those of its neighbours; facts and
/// suggestions alike (callers tell them apart), newest first.
pub fn neighbours<'a>(links: &'a [Link], entity: &Entity, hops: u8) -> Vec<Neighbour<'a>> {
    let mut out: Vec<Neighbour<'a>> = around(links, entity)
        .into_iter()
        .map(|(link, other)| Neighbour {
            link,
            other,
            hops: 1,
        })
        .collect();
    if hops >= 2 {
        let first: Vec<&Entity> = out.iter().map(|n| n.other).collect();
        for near in first {
            for (link, other) in around(links, near) {
                let known = other == entity || out.iter().any(|n| std::ptr::eq(n.link, link));
                if !known {
                    out.push(Neighbour {
                        link,
                        other,
                        hops: 2,
                    });
                }
            }
        }
    }
    out.sort_by_key(|n| (n.hops, std::cmp::Reverse((n.link.valid_from, n.link.id))));
    out
}

/// The current links touching `entity`, each with its other end.
fn around<'a>(links: &'a [Link], entity: &Entity) -> Vec<(&'a Link, &'a Entity)> {
    links
        .iter()
        .filter(|l| l.replaced_at.is_none())
        .filter_map(|l| match (&l.from == entity, &l.to == entity) {
            (true, _) => Some((l, &l.to)),
            (_, true) => Some((l, &l.from)),
            _ => None,
        })
        .collect()
}

/// The inferred links of `entity`: suggestions waiting for a person, oldest first.
pub fn suggestions<'a>(links: &'a [Link], entity: &Entity) -> Vec<&'a Link> {
    let mut list: Vec<&Link> = links
        .iter()
        .filter(|l| l.replaced_at.is_none() && l.confidence.is_suggestion())
        .filter(|l| &l.from == entity || &l.to == entity)
        .collect();
    list.sort_by_key(|l| (l.valid_from, l.id));
    list
}

#[cfg(test)]
mod tests {
    use super::{neighbours, suggestions};
    use crate::store::{Confidence, Entity, EntityKind, Link, Relation};

    fn link(
        id: i64,
        from: Entity,
        relation: Relation,
        to: Entity,
        confidence: Confidence,
        at: i64,
    ) -> Link {
        Link {
            id,
            from,
            relation,
            to,
            confidence,
            source: "test".into(),
            reason: Some("why".into()),
            valid_from: at,
            replaced_at: None,
        }
    }

    fn e(kind: EntityKind, id: &str) -> Entity {
        Entity::new(kind, id)
    }

    fn sample() -> Vec<Link> {
        let task = e(EntityKind::Task, "3");
        let mut replaced = link(
            5,
            e(EntityKind::Session, "9"),
            Relation::WorkedOn,
            task.clone(),
            Confidence::Declared,
            5,
        );
        replaced.replaced_at = Some(6);
        vec![
            link(
                1,
                e(EntityKind::Session, "6"),
                Relation::WorkedOn,
                task.clone(),
                Confidence::Observed,
                10,
            ),
            link(
                2,
                e(EntityKind::Evidence, "4"),
                Relation::About,
                task.clone(),
                Confidence::Observed,
                30,
            ),
            link(
                3,
                e(EntityKind::Evidence, "4"),
                Relation::Verifies,
                e(EntityKind::Commit, "a82f3c1"),
                Confidence::Verified,
                30,
            ),
            link(
                4,
                e(EntityKind::PullRequest, "u/250"),
                Relation::Implements,
                task,
                Confidence::Inferred,
                20,
            ),
            replaced,
        ]
    }

    #[test]
    fn a_tasks_neighbours_are_current_links_newest_first() {
        let links = sample();
        let task = e(EntityKind::Task, "3");
        let near: Vec<i64> = neighbours(&links, &task, 1)
            .iter()
            .map(|n| n.link.id)
            .collect();
        assert_eq!(
            near,
            [2, 4, 1],
            "the replaced link is history, not a neighbour"
        );
    }

    #[test]
    fn two_hops_reach_the_commit_its_evidence_verifies() {
        let links = sample();
        let task = e(EntityKind::Task, "3");
        let far = neighbours(&links, &task, 2);
        let commit = far
            .iter()
            .find(|n| n.hops == 2)
            .map(|n| n.other.id.as_str());
        assert_eq!(commit, Some("a82f3c1"));
    }

    #[test]
    fn inferred_links_are_suggestions() {
        let links = sample();
        let ids: Vec<i64> = suggestions(&links, &e(EntityKind::Task, "3"))
            .iter()
            .map(|l| l.id)
            .collect();
        assert_eq!(ids, [4]);
    }
}
