//! First-pass family tree: walk outward from the owner (breadth-first, so each
//! person gets their closest connection), place people in generations (parents
//! above, children below, partners and siblings level), and name the relationship
//! in plain, gender-neutral words.

use crate::people::{Relation, RelationshipRow};
use std::collections::{BTreeMap, HashMap, VecDeque};

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub person_id: i64,
    /// Generations relative to the owner: -1 parents, +1 children.
    pub generation: i32,
    /// "You", "Child", "Grandparent", "Parent-in-law", "Relative"...
    pub relation: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Tree {
    /// Generations from oldest to youngest, each in the order people were reached.
    pub rows: Vec<(i32, Vec<Node>)>,
    /// People with no chain of relationships back to the owner.
    pub unconnected: Vec<i64>,
}

/// `r` is how a neighbour relates to the current person: their generation offset
/// and the path word ("parent" = the neighbour is the current person's parent).
fn step(r: Relation) -> (i32, &'static str) {
    match r {
        Relation::ParentOf => (-1, "parent"),
        Relation::ChildOf => (1, "child"),
        Relation::PartnerOf => (0, "partner"),
        Relation::SiblingOf => (0, "sibling"),
    }
}

fn label(path: &[&str]) -> String {
    let s = match path {
        [] => "You",
        ["parent"] => "Parent",
        ["child"] => "Child",
        ["partner"] => "Partner",
        ["sibling"] | ["parent", "child"] => "Sibling",
        ["parent", "parent"] => "Grandparent",
        ["parent", "parent", "parent"] => "Great-grandparent",
        ["child", "child"] => "Grandchild",
        ["child", "child", "child"] => "Great-grandchild",
        ["parent", "sibling"] | ["parent", "parent", "child"] => "Aunt or uncle",
        ["sibling", "child"] | ["parent", "child", "child"] => "Niece or nephew",
        ["parent", "sibling", "child"] | ["parent", "parent", "child", "child"] => "Cousin",
        ["partner", "parent"] => "Parent-in-law",
        ["child", "partner"] => "Child-in-law",
        ["sibling", "partner"] | ["partner", "sibling"] => "Sibling-in-law",
        ["partner", "child"] => "Stepchild",
        ["parent", "partner"] => "Step-parent",
        ["parent", "parent", "partner"] => "Grandparent",
        _ => "Relative",
    };
    s.to_string()
}

/// `people`: every person id in the owner's tree, in display order.
pub fn build(me: i64, people: &[i64], rels: &[RelationshipRow]) -> Tree {
    // edges[who] = (neighbour, how the neighbour relates to who)
    let mut edges: HashMap<i64, Vec<(i64, Relation)>> = HashMap::new();
    for r in rels {
        for who in [r.person_a, r.person_b] {
            if let Some((other, rel)) = r.from_side(who) {
                // `rel` is how `who` relates to `other`; store how `other` relates to `who`.
                let back = match rel {
                    Relation::ParentOf => Relation::ChildOf,
                    Relation::ChildOf => Relation::ParentOf,
                    x => x,
                };
                edges.entry(who).or_default().push((other, back));
            }
        }
    }
    // Partners first, so couples land next to each other in a row.
    for list in edges.values_mut() {
        list.sort_by_key(|(_, r)| !matches!(r, Relation::PartnerOf));
    }

    let mut placed: HashMap<i64, (i32, Vec<&'static str>)> = HashMap::new();
    let mut order: Vec<i64> = Vec::new();
    let mut queue = VecDeque::from([me]);
    placed.insert(me, (0, Vec::new()));
    order.push(me);
    while let Some(cur) = queue.pop_front() {
        let (gen, path) = placed[&cur].clone();
        for &(other, rel) in edges.get(&cur).map(Vec::as_slice).unwrap_or(&[]) {
            if placed.contains_key(&other) {
                continue;
            }
            let (dg, word) = step(rel);
            let mut p = path.clone();
            p.push(word);
            placed.insert(other, (gen + dg, p));
            order.push(other);
            queue.push_back(other);
        }
    }

    let mut rows: BTreeMap<i32, Vec<Node>> = BTreeMap::new();
    for id in &order {
        let (g, path) = &placed[id];
        rows.entry(*g).or_default().push(Node {
            person_id: *id,
            generation: *g,
            relation: label(path),
        });
    }
    Tree {
        rows: rows.into_iter().collect(),
        unconnected: people.iter().copied().filter(|id| !placed.contains_key(id)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(id: i64, a: i64, b: i64, kind: &str) -> RelationshipRow {
        RelationshipRow { id, person_a: a, person_b: b, kind: kind.into() }
    }

    fn relation_of(t: &Tree, id: i64) -> (i32, String) {
        t.rows
            .iter()
            .flat_map(|(_, r)| r)
            .find(|n| n.person_id == id)
            .map(|n| (n.generation, n.relation.clone()))
            .unwrap()
    }

    #[test]
    fn just_me() {
        let t = build(1, &[1], &[]);
        assert_eq!(t.rows.len(), 1);
        assert_eq!(relation_of(&t, 1), (0, "You".into()));
        assert!(t.unconnected.is_empty());
    }

    #[test]
    fn me_and_a_child() {
        // 1 is parent of 2.
        let t = build(1, &[1, 2], &[rel(1, 1, 2, "parent")]);
        assert_eq!(relation_of(&t, 2), (1, "Child".into()));
        assert_eq!(t.rows.iter().map(|(g, _)| *g).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn a_three_generation_family() {
        // 1 me, 2 partner, 3 child, 4 my parent, 5 my parent's other child,
        // 6 that sibling's child, 7 partner's parent, 8 child's partner, 9 unrelated.
        let rels = [
            rel(1, 1, 2, "partner"),
            rel(2, 1, 3, "parent"),
            rel(3, 2, 3, "parent"),
            rel(4, 4, 1, "parent"),
            rel(5, 4, 5, "parent"),
            rel(6, 5, 6, "parent"),
            rel(7, 7, 2, "parent"),
            rel(8, 3, 8, "partner"),
        ];
        let t = build(1, &[1, 2, 3, 4, 5, 6, 7, 8, 9], &rels);
        assert_eq!(relation_of(&t, 2), (0, "Partner".into()));
        assert_eq!(relation_of(&t, 3), (1, "Child".into()));
        assert_eq!(relation_of(&t, 4), (-1, "Parent".into()));
        assert_eq!(relation_of(&t, 5), (0, "Sibling".into()));
        assert_eq!(relation_of(&t, 6), (1, "Niece or nephew".into()));
        assert_eq!(relation_of(&t, 7), (-1, "Parent-in-law".into()));
        assert_eq!(relation_of(&t, 8), (1, "Child-in-law".into()));
        assert_eq!(t.unconnected, [9]);
        // Oldest generation first; my partner sits right after me.
        assert_eq!(t.rows.iter().map(|(g, _)| *g).collect::<Vec<_>>(), [-1, 0, 1]);
        let mine: Vec<i64> = t.rows[1].1.iter().map(|n| n.person_id).collect();
        assert_eq!(&mine[..2], [1, 2]);
    }
}
