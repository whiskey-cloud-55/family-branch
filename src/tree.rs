//! First-pass family tree: walk outward from the owner (breadth-first, so each
//! person gets their closest connection), place people in generations (parents
//! above, children below, partners and siblings level), and name the relationship
//! in plain, gender-neutral words.

use crate::people::{Relation, RelationshipRow};
use std::collections::{BTreeMap, HashMap, VecDeque};

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub person_id: String,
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
    pub unconnected: Vec<String>,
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
pub fn build(me: &str, people: &[String], rels: &[RelationshipRow]) -> Tree {
    // edges[who] = (neighbour, how the neighbour relates to who)
    let mut edges: HashMap<String, Vec<(String, Relation)>> = HashMap::new();
    for r in rels {
        for who in [&r.person_a, &r.person_b] {
            if let Some((other, rel)) = r.from_side(who) {
                // `rel` is how `who` relates to `other`; store how `other` relates to `who`.
                let back = match rel {
                    Relation::ParentOf => Relation::ChildOf,
                    Relation::ChildOf => Relation::ParentOf,
                    x => x,
                };
                edges.entry(who.clone()).or_default().push((other, back));
            }
        }
    }
    // Partners first, so couples land next to each other in a row.
    for list in edges.values_mut() {
        list.sort_by_key(|(_, r)| !matches!(r, Relation::PartnerOf));
    }

    let mut placed: HashMap<String, (i32, Vec<&'static str>)> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut queue = VecDeque::from([me.to_string()]);
    placed.insert(me.to_string(), (0, Vec::new()));
    order.push(me.to_string());
    while let Some(cur) = queue.pop_front() {
        let (gen, path) = placed[&cur].clone();
        for (other, rel) in edges.get(&cur).map(Vec::as_slice).unwrap_or(&[]) {
            if placed.contains_key(other) {
                continue;
            }
            let (dg, word) = step(*rel);
            let mut p = path.clone();
            p.push(word);
            placed.insert(other.clone(), (gen + dg, p));
            order.push(other.clone());
            queue.push_back(other.clone());
        }
    }

    let mut rows: BTreeMap<i32, Vec<Node>> = BTreeMap::new();
    for id in &order {
        let (g, path) = &placed[id];
        rows.entry(*g).or_default().push(Node {
            person_id: id.clone(),
            generation: *g,
            relation: label(path),
        });
    }
    Tree {
        rows: rows.into_iter().collect(),
        unconnected: people.iter().filter(|id| !placed.contains_key(*id)).cloned().collect(),
    }
}

// ---------------------------------------------------------------------------
// Drawing: card positions and connecting lines, in pixels.

pub const CARD_W: i32 = 168;
pub const CARD_H: i32 = 68;
const ROW_STEP: i32 = 188;
const PAD: i32 = 24;
const COUPLE_GAP: i32 = 24;
const UNIT_GAP: i32 = 24;
const GROUP_GAP: i32 = 48;

#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub person_id: String,
    pub x: i32,
    pub y: i32,
}

/// A 2px line segment (horizontal or vertical) as a box.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Default, PartialEq)]
pub struct Layout {
    pub width: i32,
    pub height: i32,
    pub cards: Vec<Placed>,
    pub lines: Vec<Line>,
}

/// Which generations to show: `count` rows around the owner, preferring their
/// children, then parents, then grandparents, and only rows that have people.
pub fn pick_generations(t: &Tree, count: usize) -> Vec<i32> {
    let have: Vec<i32> = t.rows.iter().map(|(g, _)| *g).collect();
    let mut picked: Vec<i32> = [0, 1, -1, -2, 2, -3, 3, -4, 4]
        .into_iter()
        .filter(|g| have.contains(g))
        .take(count.max(1))
        .collect();
    picked.sort();
    picked
}

fn hline(x1: i32, x2: i32, y: i32) -> Line {
    let (a, b) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
    Line { x: a - 1, y: y - 1, w: b - a + 2, h: 2 }
}

fn vline(x: i32, y1: i32, y2: i32) -> Line {
    let (a, b) = if y1 <= y2 { (y1, y2) } else { (y2, y1) };
    Line { x: x - 1, y: a, w: 2, h: b - a }
}

/// Lay out the given generations: partners side by side joined by a line, and
/// each set of children hung from a bar under their parents.
pub fn layout(t: &Tree, rels: &[RelationshipRow], gens: &[i32]) -> Layout {
    let mut parents_of: HashMap<String, Vec<String>> = HashMap::new();
    let mut partners_of: HashMap<String, Vec<String>> = HashMap::new();
    for r in rels {
        match r.kind.as_str() {
            "parent" => parents_of.entry(r.person_b.clone()).or_default().push(r.person_a.clone()),
            "partner" => {
                partners_of.entry(r.person_a.clone()).or_default().push(r.person_b.clone());
                partners_of.entry(r.person_b.clone()).or_default().push(r.person_a.clone());
            }
            _ => {}
        }
    }
    let rows: Vec<(i32, Vec<String>)> = t
        .rows
        .iter()
        .filter(|(g, _)| gens.contains(g))
        .map(|(g, nodes)| (*g, nodes.iter().map(|n| n.person_id.clone()).collect()))
        .collect();

    let mut out = Layout::default();
    let mut at: HashMap<String, (i32, i32)> = HashMap::new(); // id -> (x, y)
    let mut gen_of: HashMap<String, i32> = HashMap::new();
    // Parents shown in the row above, per child.
    let mut shown_parents: HashMap<String, Vec<String>> = HashMap::new();

    for (ri, (g, ids)) in rows.iter().enumerate() {
        let y = PAD + ri as i32 * ROW_STEP;
        let center = |ps: &Vec<String>, at: &HashMap<String, (i32, i32)>| -> i32 {
            ps.iter().map(|p| at[p].0 + CARD_W / 2).sum::<i32>() / ps.len() as i32
        };
        for id in ids {
            let mut ps: Vec<String> = parents_of
                .get(id)
                .map(|v| v.iter().filter(|p| gen_of.get(*p) == Some(&(g - 1))).cloned().collect())
                .unwrap_or_default();
            ps.sort();
            if !ps.is_empty() {
                shown_parents.insert(id.clone(), ps);
            }
        }
        // Children under their parents (left to right); the rest keep walk order.
        let mut sorted = ids.clone();
        sorted.sort_by_key(|id| match shown_parents.get(id) {
            Some(ps) => (0, center(ps, &at)),
            None => (1, 0),
        });
        // Units: a person and their partners in this row, side by side.
        let mut used = std::collections::HashSet::new();
        let mut units: Vec<(Option<Vec<String>>, Vec<String>)> = Vec::new();
        for id in &sorted {
            if !used.insert(id.clone()) {
                continue;
            }
            let mut unit = vec![id.clone()];
            for p in partners_of.get(id).map(Vec::as_slice).unwrap_or(&[]) {
                if ids.contains(p) && used.insert(p.clone()) {
                    unit.push(p.clone());
                }
            }
            let key = unit.iter().find_map(|m| shown_parents.get(m).cloned());
            units.push((key, unit));
        }
        // Groups: consecutive units with the same parents, centred under them.
        let mut cursor = PAD;
        let mut i = 0;
        while i < units.len() {
            let key = units[i].0.clone();
            let mut j = i;
            while j < units.len() && units[j].0 == key {
                j += 1;
            }
            let unit_w = |u: &Vec<String>| u.len() as i32 * CARD_W + (u.len() as i32 - 1) * COUPLE_GAP;
            let width: i32 =
                units[i..j].iter().map(|(_, u)| unit_w(u)).sum::<i32>() + (j - i - 1) as i32 * UNIT_GAP;
            let mut x = match &key {
                Some(ps) => cursor.max(center(ps, &at) - width / 2),
                None => cursor,
            };
            for (_, unit) in &units[i..j] {
                for (k, id) in unit.iter().enumerate() {
                    let cx = x + k as i32 * (CARD_W + COUPLE_GAP);
                    at.insert(id.clone(), (cx, y));
                    gen_of.insert(id.clone(), *g);
                    out.cards.push(Placed { person_id: id.clone(), x: cx, y });
                }
                x += unit_w(unit) + UNIT_GAP;
            }
            cursor = x - UNIT_GAP + GROUP_GAP;
            i = j;
        }
    }

    // Partner lines between neighbours.
    let mut done = std::collections::HashSet::new();
    for (a, list) in &partners_of {
        for b in list {
            let (Some(&(xa, ya)), Some(&(xb, yb))) = (at.get(a), at.get(b)) else { continue };
            if ya == yb && (xa - xb).abs() == CARD_W + COUPLE_GAP && done.insert((a.min(b).clone(), a.max(b).clone())) {
                out.lines.push(hline(xa.min(xb) + CARD_W, xa.max(xb), ya + CARD_H / 2));
            }
        }
    }
    // Children hung from a bar under their parents.
    let mut families: Vec<(Vec<String>, Vec<String>)> = Vec::new();
    for c in &out.cards {
        if let Some(ps) = shown_parents.get(&c.person_id) {
            match families.iter_mut().find(|(k, _)| k == ps) {
                Some((_, kids)) => kids.push(c.person_id.clone()),
                None => families.push((ps.clone(), vec![c.person_id.clone()])),
            }
        }
    }
    for (ps, kids) in &families {
        let py = at[&ps[0]].1;
        let bus = py + CARD_H + (ROW_STEP - CARD_H) / 2;
        let mut xs: Vec<i32> = Vec::new();
        let couple = ps.len() == 2
            && at[&ps[0]].1 == at[&ps[1]].1
            && (at[&ps[0]].0 - at[&ps[1]].0).abs() == CARD_W + COUPLE_GAP
            && partners_of.get(&ps[0]).is_some_and(|v| v.contains(&ps[1]));
        if couple {
            let x = (at[&ps[0]].0 + at[&ps[1]].0 + CARD_W) / 2;
            out.lines.push(vline(x, py + CARD_H / 2, bus));
            xs.push(x);
        } else {
            for p in ps {
                let x = at[p].0 + CARD_W / 2;
                out.lines.push(vline(x, at[p].1 + CARD_H, bus));
                xs.push(x);
            }
        }
        for k in kids {
            let (kx, ky) = at[k];
            let x = kx + CARD_W / 2;
            out.lines.push(vline(x, bus, ky));
            xs.push(x);
        }
        let (lo, hi) = (*xs.iter().min().unwrap(), *xs.iter().max().unwrap());
        if hi > lo {
            out.lines.push(hline(lo, hi, bus));
        }
    }

    out.width = out.cards.iter().map(|c| c.x + CARD_W).max().unwrap_or(0) + PAD;
    out.height = if rows.is_empty() { 0 } else { PAD * 2 + (rows.len() as i32 - 1) * ROW_STEP + CARD_H };
    out
}

// ---------------------------------------------------------------------------
// Dates as stored in fields: "1990-02-03", "--02-03" (no year), or free text.

/// The year of a date like "1990-02-03" or "1990".
pub fn year(value: &str) -> Option<&str> {
    let v = value.trim();
    (v.len() >= 4 && v.as_bytes()[..4].iter().all(u8::is_ascii_digit)).then(|| &v[..4])
}

/// Month and day of "1990-02-03" or "--02-03".
pub fn month_day(value: &str) -> Option<(u32, u32)> {
    let v = value.trim();
    let rest = v.strip_prefix("--").or_else(|| (year(v).is_some() && v.get(4..5) == Some("-")).then(|| &v[5..]))?;
    let (m, d) = rest.get(..5)?.split_once('-')?;
    let (m, d): (u32, u32) = (m.parse().ok()?, d.parse().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some((m, d))
}

pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Today's date (UTC) as (year, month, day).
pub fn today() -> (i64, u32, u32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    civil_from_days(secs.div_euclid(86400))
}

/// The (year, month, day) of a day number from `days_from_civil`.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// Days from `today` until the next (month, day), 0 if it's today.
pub fn days_until(today: (i64, u32, u32), md: (u32, u32)) -> i64 {
    let (y, m, d) = today;
    let now = days_from_civil(y, m, d);
    let this = days_from_civil(y, md.0, md.1);
    if this >= now { this - now } else { days_from_civil(y + 1, md.0, md.1) - now }
}

pub fn month_name(m: u32) -> &'static str {
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(m.clamp(1, 12) - 1) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(_n: i64, a: i64, b: i64, kind: &str) -> RelationshipRow {
        RelationshipRow { person_a: a.to_string(), person_b: b.to_string(), kind: kind.into() }
    }

    fn ids(list: &[i64]) -> Vec<String> {
        list.iter().map(i64::to_string).collect()
    }

    fn relation_of(t: &Tree, id: i64) -> (i32, String) {
        let id = id.to_string();
        t.rows
            .iter()
            .flat_map(|(_, r)| r)
            .find(|n| n.person_id == id)
            .map(|n| (n.generation, n.relation.clone()))
            .unwrap()
    }

    #[test]
    fn just_me() {
        let t = build("1", &ids(&[1]), &[]);
        assert_eq!(t.rows.len(), 1);
        assert_eq!(relation_of(&t, 1), (0, "You".into()));
        assert!(t.unconnected.is_empty());
    }

    #[test]
    fn me_and_a_child() {
        // 1 is parent of 2.
        let t = build("1", &ids(&[1, 2]), &[rel(1, 1, 2, "parent")]);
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
        let t = build("1", &ids(&[1, 2, 3, 4, 5, 6, 7, 8, 9]), &rels);
        assert_eq!(relation_of(&t, 2), (0, "Partner".into()));
        assert_eq!(relation_of(&t, 3), (1, "Child".into()));
        assert_eq!(relation_of(&t, 4), (-1, "Parent".into()));
        assert_eq!(relation_of(&t, 5), (0, "Sibling".into()));
        assert_eq!(relation_of(&t, 6), (1, "Niece or nephew".into()));
        assert_eq!(relation_of(&t, 7), (-1, "Parent-in-law".into()));
        assert_eq!(relation_of(&t, 8), (1, "Child-in-law".into()));
        assert_eq!(t.unconnected, ["9"]);
        // Oldest generation first; my partner sits right after me.
        assert_eq!(t.rows.iter().map(|(g, _)| *g).collect::<Vec<_>>(), [-1, 0, 1]);
        let mine: Vec<String> = t.rows[1].1.iter().map(|n| n.person_id.clone()).collect();
        assert_eq!(&mine[..2], ["1", "2"]);
    }

    #[test]
    fn layout_joins_couples_and_hangs_children_under_them() {
        // 4 + 5 are 1's parents; 1 + 2 partners; 3 and 6 are children of 1 and 2.
        let rels = [
            rel(1, 4, 1, "parent"),
            rel(2, 5, 1, "parent"),
            rel(3, 4, 5, "partner"),
            rel(4, 1, 2, "partner"),
            rel(5, 1, 3, "parent"),
            rel(6, 2, 3, "parent"),
            rel(7, 1, 6, "parent"),
            rel(8, 2, 6, "parent"),
        ];
        let t = build("1", &ids(&[1, 2, 3, 4, 5, 6]), &rels);
        let gens = pick_generations(&t, 3);
        assert_eq!(gens, [-1, 0, 1]);
        let l = layout(&t, &rels, &gens);
        let at = |id: i64| l.cards.iter().find(|c| c.person_id == id.to_string()).map(|c| (c.x, c.y)).unwrap();
        // Partners side by side in each row.
        assert_eq!(at(1).1, at(2).1);
        assert_eq!((at(1).0 - at(2).0).abs(), CARD_W + COUPLE_GAP);
        assert_eq!((at(4).0 - at(5).0).abs(), CARD_W + COUPLE_GAP);
        // Children centred under their parents.
        let couple_mid = (at(1).0 + at(2).0 + CARD_W) / 2;
        let kids_mid = (at(3).0 + at(6).0 + CARD_W) / 2;
        assert_eq!(couple_mid, kids_mid);
        // No overlapping cards.
        for a in &l.cards {
            for b in &l.cards {
                if a.person_id != b.person_id && a.y == b.y {
                    assert!((a.x - b.x).abs() >= CARD_W, "{a:?} overlaps {b:?}");
                }
            }
        }
        // 2 partner lines; grandparents -> me: drop, my drop, bar;
        // us -> our 2 children: drop, 2 child drops, bar.
        assert_eq!(l.lines.len(), 2 + 3 + 4);
        assert!(l.lines.iter().all(|x| x.w > 0 && x.h > 0));
        assert!(l.width > 0 && l.height == 2 * 24 + 2 * 188 + CARD_H);
    }

    #[test]
    fn fewer_generations_prefer_children_then_parents() {
        let rels = [rel(1, 4, 1, "parent"), rel(2, 1, 3, "parent")];
        let t = build("1", &ids(&[1, 3, 4]), &rels);
        assert_eq!(pick_generations(&t, 2), [0, 1]);
        assert_eq!(pick_generations(&t, 4), [-1, 0, 1]);
        let t = build("1", &ids(&[1, 4]), &[rel(1, 4, 1, "parent")]);
        assert_eq!(pick_generations(&t, 2), [-1, 0]);
    }

    #[test]
    fn dates_from_fields() {
        assert_eq!(year("1990-02-03"), Some("1990"));
        assert_eq!(year("--02-03"), None);
        assert_eq!(year("about 1900"), None);
        assert_eq!(month_day("1990-02-03"), Some((2, 3)));
        assert_eq!(month_day("--12-18"), Some((12, 18)));
        assert_eq!(month_day("1990"), None);
        assert_eq!(month_day("1990-13-01"), None);
        assert_eq!(days_until((2026, 12, 10), (12, 18)), 8);
        assert_eq!(days_until((2026, 12, 10), (12, 10)), 0);
        assert_eq!(days_until((2026, 12, 10), (1, 3)), 24);
        assert_eq!(days_until((2026, 12, 10), (12, 9)), 364);
        let (y, m, d) = today();
        assert!(y >= 2024 && (1..=12).contains(&m) && (1..=31).contains(&d));
        assert_eq!(days_from_civil(1970, 1, 1), 0);
    }
}
