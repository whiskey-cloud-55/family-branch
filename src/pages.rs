//! Minimal server-rendered pages. Every value from outside goes through `esc`.

use crate::{
    db::Account,
    immich::ImmichPerson,
    immich::Asset,
    journal::{self, EntryView},
    people::{self, PersonView, RelationshipRow},
    store,
    tree,
};
use std::collections::{HashMap, HashSet};

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

const HEAD: &str = r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Family Branch</title><style>
*{box-sizing:border-box}body{margin:0;font:16px/1.55 system-ui,-apple-system,sans-serif;color:#1F2A24;background:#FAF9F5}
a{color:#1F4F85}a:hover{color:#1F5C42}h1{font-size:36px;font-weight:600;letter-spacing:-.01em;margin:0}h2{font-size:22px;font-weight:600;margin:0 0 12px}h3{font-size:18px;font-weight:600;margin:16px 0 8px}h4{font-size:15px;margin:16px 0 4px}
main{max-width:1240px;margin:0 auto;padding:40px 40px 72px}main.narrow{max-width:960px}
.subtitle{color:#4A5750;margin:4px 0 0}.muted{color:#4A5750;font-size:14px}.err{color:#B3261E;font-weight:500}
.notice{padding:12px 16px;border-radius:12px;background:#E1EEE6;color:#1F2A24}
.box{background:#fff;border:1px solid #DDE4DD;border-radius:16px;padding:24px 28px;margin-top:24px}
label{display:block;font-size:14px;font-weight:600;color:#4A5750}
input,select,textarea{font:inherit;font-weight:400;color:#1F2A24;width:100%;padding:10px 14px;margin:6px 0 14px;border:1px solid #C9D3CB;border-radius:10px;background:#fff}
button,.btn{font:inherit;font-size:16px;font-weight:600;cursor:pointer;display:inline-flex;align-items:center;justify-content:center;min-height:48px;padding:0 22px;border-radius:12px;border:0;background:#1F5C42;color:#fff;text-decoration:none}
.btn:hover{color:#fff}.btn.outline,button.outline{background:transparent;border:1.5px solid #2F6FB0;color:#1F4F85}
form.inline{display:inline;margin:0}form.inline button{min-height:34px;padding:0 12px;font-size:14px;border-radius:9px;background:transparent;border:1.5px solid #2F6FB0;color:#1F4F85}
table{border-collapse:collapse;width:100%}td,th{padding:10px 8px;border-bottom:1px solid #EDF1ED;text-align:left;vertical-align:top}
.tag,.chip{display:inline-block;font-size:13px;font-weight:600;padding:3px 12px;border-radius:14px;white-space:nowrap}.tag{background:#FBE3D2;color:#8A3E0C}.chip{background:#E1EEE6;color:#1F5C42;text-decoration:none;margin:0 6px 6px 0}.chip.blue{background:#DCE9F7;color:#1F4F85}
.t0{background:#CFE6DA;color:#1F5C42}.t1{background:#FBE3D2;color:#8A3E0C}.t2{background:#DCE9F7;color:#1F4F85}
.face{width:80px;height:80px;border-radius:50%;object-fit:cover;display:inline-flex;align-items:center;justify-content:center;font-size:26px;font-weight:600;vertical-align:middle;flex:none}.small-face{width:40px;height:40px;font-size:14px}.person-title .face{width:64px;height:64px;font-size:22px;margin-right:12px}
.faces{display:flex;flex-wrap:wrap;gap:12px}.facepick{margin:0}.facepick button{width:120px;min-height:0;padding:10px;display:flex;flex-direction:column;align-items:center;gap:4px;background:#fff;border:1px solid #DDE4DD;border-radius:12px;color:#1F2A24;font-size:14px;font-weight:600}.facepick button:hover{border-color:#2F6FB0}.facepick img{width:72px;height:72px;border-radius:50%;object-fit:cover;background:#EDF1ED}.rel{font-size:12px;color:#4A5750;font-weight:500}
.rel-add select{width:auto;margin:0 6px}.rel-add button{margin-left:6px}
details.add{margin:12px 0}details.add summary{cursor:pointer;color:#1F5C42;font-weight:600}details.add form{margin-top:12px;max-width:520px}
header.top{display:flex;align-items:center;gap:32px;flex-wrap:wrap;padding:16px 40px;min-height:72px;background:#FAF9F5;border-bottom:1px solid #DDE4DD}
.brand{display:flex;align-items:center;gap:12px;text-decoration:none;color:#1F2A24;font-size:20px;font-weight:600}.brand:hover{color:#1F2A24}
nav.main{display:flex;gap:4px;flex-wrap:wrap}nav.main a{padding:10px 16px;border-radius:20px;text-decoration:none;font-weight:500;color:#1F2A24}nav.main a.on{font-weight:600;color:#1F5C42;background:#E1EEE6}
.spacer{flex:1 1 0}form.search input{width:240px;height:40px;margin:0;padding:0 16px;border-radius:20px}
details.account{position:relative}details.account summary{list-style:none;cursor:pointer;border-radius:50%}details.account summary::-webkit-details-marker{display:none}
details.account summary:focus-visible{outline:2px solid #2F6FB0;outline-offset:2px}.avatar{width:40px;height:40px;border-radius:50%;object-fit:cover;background:#DCE9F7;color:#1F4F85;display:flex;align-items:center;justify-content:center;font-size:14px;font-weight:600}
.menu{position:absolute;right:0;top:50px;min-width:260px;background:#fff;border:1px solid #DDE4DD;border-radius:14px;box-shadow:0 8px 24px #1F2A2422;padding:6px 0;z-index:10}
.menu>*{display:block;margin:0;padding:8px 16px}.menu hr{padding:0;border:0;border-top:1px solid #EDF1ED;margin:6px 0}.menu a{color:#1F2A24;text-decoration:none}.menu a:hover,.menu button:hover{background:#F3F7F4}
.menu form{padding:0}.menu button{width:100%;min-height:0;padding:8px 16px;justify-content:flex-start;font-weight:500;background:none;border-radius:0;color:#1F2A24}
.tree-head{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:16px;margin-bottom:24px}
.legend{display:flex;align-items:center;gap:20px;flex-wrap:wrap;font-size:14px;color:#4A5750}.legend span.k{display:inline-flex;align-items:center;gap:6px}
.sw-sel{width:14px;height:14px;border-radius:4px;border:2px solid #2F6FB0}.sw-bd{width:14px;height:14px;border-radius:7px;background:#E07A2F}
.toggle{display:flex;gap:4px;padding:4px;border-radius:12px;background:#EDF1ED}.toggle a{min-height:40px;display:flex;align-items:center;padding:0 16px;border-radius:9px;color:#1F2A24;text-decoration:none;font-size:15px;font-weight:500}.toggle a.on{background:#fff;color:#1F5C42;font-weight:600}
.tree-row{display:flex;flex-wrap:wrap;gap:24px;align-items:flex-start}.tree-wrap{flex:1 1 600px;min-width:0;overflow-x:auto;background:#F3F7F4;border:1px solid #DDE4DD;border-radius:16px}
.canvas{position:relative}.ln{position:absolute;background:#B9C8BE}
.tcard{position:absolute;width:168px;height:68px;padding:0 12px;display:flex;align-items:center;gap:10px;background:#fff;border:1px solid #C9D3CB;border-radius:12px;text-decoration:none;color:#1F2A24}.tcard:hover{color:#1F2A24;border-color:#2F6FB0}.tcard.sel{border:2px solid #2F6FB0}
.tcard .av{flex:0 0 40px;width:40px;height:40px;border-radius:20px;display:flex;align-items:center;justify-content:center;font-size:14px;font-weight:600;object-fit:cover}
.tcard .nm{display:flex;flex-direction:column;min-width:0}.tcard .nm b{font-size:14px;font-weight:600;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.tcard .nm span{font-size:12px;color:#4A5750;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.bday{position:absolute;padding:3px 10px;border-radius:12px;background:#FBE3D2;color:#8A3E0C;font-size:12px;font-weight:600}
.loose{display:flex;flex-wrap:wrap;gap:12px}.loose .tcard{position:static}
.panel{flex:1 1 288px;max-width:320px;min-width:260px;background:#fff;border:1px solid #DDE4DD;border-radius:16px;padding:24px;display:flex;flex-direction:column;gap:16px}
.btn.orange{background:#E07A2F;color:#1F2A24}.btn.orange:hover{color:#1F2A24;background:#EE8E46}.btn.small{min-height:36px;padding:0 14px;font-size:14px;border-radius:9px}
.jrow{display:flex;flex-wrap:wrap;gap:24px;align-items:flex-start}
.cal{flex:1 1 400px;max-width:520px;background:#fff;border:1px solid #DDE4DD;border-radius:16px;padding:20px 20px 12px}
.cal-head{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:8px}.cal-head h2{margin:0;font-size:20px}
.cal-head a{display:flex;align-items:center;justify-content:center;width:40px;height:40px;border-radius:20px;text-decoration:none;font-size:20px;color:#1F2A24}.cal-head a:hover{background:#EDF1ED}
.cal table{table-layout:fixed}.cal th{font-size:12px;font-weight:600;color:#4A5750;text-align:center;padding:4px 0;border:0}.cal td{padding:3px;border:0}
.day{display:flex;flex-direction:column;justify-content:space-between;aspect-ratio:1;border-radius:10px;padding:5px 7px;text-decoration:none;color:#1F2A24;background:#F3F7F4 center/cover no-repeat;font-size:14px;font-weight:500}
.day:hover{color:#1F2A24;box-shadow:inset 0 0 0 2px #2F6FB0}.day.has{background-color:#FBE3D2}.day.photo{color:#fff;text-shadow:0 1px 3px #000a}.day.photo:hover{color:#fff}
.day.today .n{display:inline-flex;align-items:center;justify-content:center;width:24px;height:24px;margin:-2px 0 0 -4px;border-radius:12px;background:#1F5C42;color:#fff;text-shadow:none}
.day.sel{box-shadow:inset 0 0 0 3px #2F6FB0}.day .cnt{align-self:flex-end;font-size:11px;font-weight:600;line-height:18px;background:#E07A2F;color:#fff;border-radius:9px;padding:0 6px;text-shadow:none}
.month-list{list-style:none;margin:12px 0 0;padding:12px 0 0;border-top:1px solid #EDF1ED;font-size:14px}.month-list li{padding:3px 0}.month-list .when{margin-right:8px}
.dayview{flex:999 1 520px;min-width:0;background:#fff;border:1px solid #DDE4DD;border-radius:20px;padding:32px 36px;display:flex;flex-direction:column;gap:8px}
.dayview .dh{display:flex;flex-wrap:wrap;align-items:flex-end;justify-content:space-between;gap:12px}.dayview .dh h2{font-size:32px;margin:0;letter-spacing:-.01em}
.entry{border-top:1px solid #EDF1ED;padding-top:20px;margin-top:16px;display:flex;flex-direction:column;gap:12px}.entry h3{font-size:24px;margin:0}
.when{font-size:14px;font-weight:600;color:#8A3E0C}
.who-chip{display:inline-flex;align-items:center;gap:8px;padding:4px 14px 4px 4px;border-radius:20px;background:#DCE9F7;color:#1F4F85;font-size:14px;font-weight:600;text-decoration:none;align-self:flex-start}.who-chip .face{width:32px;height:32px;font-size:12px}
.story p{margin:0 0 12px;font-size:17px;line-height:1.7;max-width:680px}
.photos{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:8px}.photos img{width:100%;aspect-ratio:1;object-fit:cover;border-radius:10px;background:#EDF1ED;display:block}
.pick{display:grid;grid-template-columns:repeat(auto-fill,minmax(120px,1fr));gap:8px;margin:8px 0 16px}.pick label{position:relative;margin:0;cursor:pointer}
.pick input{position:absolute;top:8px;left:8px;width:22px;height:22px;margin:0}.pick img{width:100%;aspect-ratio:1;object-fit:cover;border-radius:10px;border:3px solid transparent;display:block;background:#EDF1ED}.pick input:checked+img{border-color:#2F6FB0}
.pick .vid{position:absolute;bottom:8px;right:8px;font-size:11px;background:#1F2A24cc;color:#fff;padding:1px 6px;border-radius:6px}
.filter{display:flex;align-items:center;gap:8px}.filter select{width:auto;margin:0}
.jlist{list-style:none;margin:0;padding:0}.jlist li{padding:8px 0;border-bottom:1px solid #EDF1ED}
.panel .who{display:flex;align-items:center;gap:14px}.panel .who .face{width:64px;height:64px;font-size:22px}.panel h2{margin:0}.panel .grp{display:flex;flex-direction:column;gap:6px}.panel .grp>span{font-size:13px;font-weight:600;color:#4A5750}.panel .first{padding-top:12px;border-top:1px solid #EDF1ED}
</style></head><body>"#;

/// Closes the account menu on an outside click or Escape. The menu works without it.
const MENU_SCRIPT: &str = r#"<script>
document.addEventListener('click',function(e){document.querySelectorAll('details.account[open]').forEach(function(d){if(!d.contains(e.target))d.removeAttribute('open')})});
document.addEventListener('keydown',function(e){if(e.key==='Escape')document.querySelectorAll('details.account[open]').forEach(function(d){d.removeAttribute('open');d.querySelector('summary').focus()})});
</script>"#;

const LOGO: &str = r##"<svg viewBox="0 0 200 200" width="40" height="40" aria-hidden="true"><rect width="200" height="200" rx="44" fill="#2F7D5B"/><path d="M58 100 C 76 48, 150 48, 192 100 C 150 152, 76 152, 58 100 Z" fill="#FAF9F5"/><path d="M18 68 C 44 68, 52 92, 70 97" fill="none" stroke="#FAF9F5" stroke-width="9" stroke-linecap="round"/><path d="M18 132 C 44 132, 52 108, 70 103" fill="none" stroke="#FAF9F5" stroke-width="9" stroke-linecap="round"/><text x="78" y="120" font-size="78" font-weight="700" font-family="system-ui, -apple-system, sans-serif" fill="#174A35">ch</text></svg>"##;

/// What the account menu shows for the signed-in user.
pub struct AccountMenu<'a> {
    pub account: &'a Account,
    pub connected: bool,
    /// The user's own Immich face, if they've linked themselves.
    pub face: Option<String>,
}

/// The top bar. `active`: "tree", "people", "journal" or "" (none).
fn top(menu: Option<&AccountMenu>, active: &str) -> String {
    let brand = format!(r#"<a class="brand" href="/">{LOGO}<span>Family Branch</span></a>"#);
    let Some(m) = menu else {
        return format!(r#"<header class="top">{brand}</header>"#);
    };
    let avatar = match &m.face {
        Some(iid) => format!(r#"<img class="avatar" src="/immich/people/{}/thumbnail" alt="">"#, esc(iid)),
        None => format!(r#"<span class="avatar">{}</span>"#, esc(&initials(&m.account.name))),
    };
    let on = |name: &str| if active == name { r#" class="on" aria-current="page""# } else { "" };
    let status = if m.connected { "Connected to Immich" } else { "Not connected to Immich" };
    format!(
        r#"<header class="top">{brand}
<nav class="main"><a href="/"{tree}>Tree</a><a href="/people"{people}>People</a><a href="/journal"{journal}>Journal</a></nav>
<span class="spacer"></span>
<form class="search" method="get" action="/people" role="search"><input type="search" name="q" aria-label="Search people" placeholder="Search people"></form>
<details class="account"><summary aria-label="Account menu for {name}" title="{name}">{avatar}</summary>
<div class="menu">
<p><strong>{name}</strong><br><span class="muted">{email}</span></p>
<p class="muted">{status}</p>
<hr>
<form method="post" action="/logout"><button type="submit">Sign out</button></form>
<a href="/disconnect">Disconnect from Immich…</a>
</div></details></header>{script}"#,
        tree = on("tree"),
        people = on("people"),
        journal = on("journal"),
        name = esc(&m.account.name),
        email = esc(&m.account.email),
        script = MENU_SCRIPT,
    )
}

const FOOT: &str = "</main></body></html>";

fn error_block(error: Option<&str>) -> String {
    error
        .map(|e| format!(r#"<p class="err" role="alert">{}</p>"#, esc(e)))
        .unwrap_or_default()
}

pub fn login(error: Option<&str>, email: &str) -> String {
    format!(
        r#"{head}{top}<main class="narrow"><div class="box" style="max-width:520px">
<h1>Sign in</h1><p class="subtitle">Use your Immich account.</p>{err}
<form method="post" action="/login" style="margin-top:20px">
<label>Email<input name="email" type="email" autocomplete="username" required value="{email}"></label>
<label>Password<input name="password" type="password" autocomplete="current-password" required></label>
<button type="submit">Sign in</button>
</form>
<p class="muted">The first time you sign in, Family Branch creates its own read-only key in Immich, named “Family Branch”. Your password is used once to do that and is never stored. You can revoke the key at any time in Immich under Account Settings → API Keys.</p>
</div>{foot}"#,
        head = HEAD,
        top = top(None, ""),
        err = error_block(error),
        email = esc(email),
        foot = FOOT,
    )
}

/// Confirm disconnecting: needs the Immich password, so it's a page, not a menu item.
pub fn disconnect(menu: &AccountMenu, error: Option<&str>) -> String {
    format!(
        r#"{head}{top}<main class="narrow"><div class="box" style="max-width:560px">
<h1>Disconnect from Immich</h1>{err}
<p>This revokes Family Branch's read-only key in Immich, deletes it here, and signs you out on every device. Your people and tree stay; sign in again to reconnect.</p>
<form method="post" action="/disconnect">
<label>Immich password<input name="password" type="password" autocomplete="current-password" required autofocus></label>
<button type="submit">Disconnect</button> <a class="btn outline" href="/">Cancel</a>
</form></div>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), ""),
        err = error_block(error),
        foot = FOOT,
    )
}

fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

/// Green, orange or blue initials, steady per person.
fn tint(id: &str) -> &'static str {
    let n: u32 = id.bytes().map(u32::from).sum();
    ["t0", "t1", "t2"][(n % 3) as usize]
}

/// A round face: the linked Immich thumbnail, or initials.
fn face(person: &PersonView, class: &str) -> String {
    match &person.immich_person_id {
        Some(iid) => format!(
            r#"<img class="{class}" src="/immich/people/{iid}/thumbnail" alt="" loading="lazy">"#,
            class = class,
            iid = esc(iid),
        ),
        None => format!(
            r#"<span class="{class} {tint}" aria-hidden="true">{}</span>"#,
            esc(&initials(&person.display_name)),
            class = class,
            tint = tint(&person.id),
        ),
    }
}

fn field_value<'a>(p: &'a PersonView, kind: &str) -> Option<&'a str> {
    p.fields.iter().find(|f| f.kind == kind).map(|f| f.value.as_str())
}

/// "1941 to 2016", "Born 1944", "Died 2016", or None.
fn lifespan(p: &PersonView) -> Option<String> {
    let born = field_value(p, "birthday").and_then(tree::year);
    let died = field_value(p, "death").and_then(tree::year);
    match (born, died) {
        (Some(b), Some(d)) => Some(format!("{b} to {d}")),
        (Some(b), None) => Some(format!("Born {b}")),
        (None, Some(d)) => Some(format!("Died {d}")),
        (None, None) => None,
    }
}

/// "Dec 18" if a living person's birthday is within the next 60 days.
fn birthday_soon(p: &PersonView, today: (i64, u32, u32)) -> Option<String> {
    if field_value(p, "death").is_some() {
        return None;
    }
    let (m, d) = tree::month_day(field_value(p, "birthday")?)?;
    (tree::days_until(today, (m, d)) <= 60).then(|| format!("{} {d}", tree::month_name(m)))
}

fn tree_card(p: &PersonView, relation: &str, href: &str, selected: bool, style: &str) -> String {
    let av = match &p.immich_person_id {
        Some(iid) => format!(r#"<img class="av" src="/immich/people/{}/thumbnail" alt="" loading="lazy">"#, esc(iid)),
        None => format!(r#"<span class="av {}">{}</span>"#, tint(&p.id), esc(&initials(&p.display_name))),
    };
    let sub = lifespan(p).unwrap_or_else(|| relation.to_string());
    format!(
        r#"<a class="tcard{sel}" href="{href}" style="{style}"{cur}>{av}<span class="nm"><b>{name}</b><span>{sub}</span></span></a>"#,
        sel = if selected { " sel" } else { "" },
        cur = if selected { r#" aria-current="true""# } else { "" },
        href = esc(href),
        name = esc(&p.display_name),
        sub = esc(&sub),
    )
}

fn name_chips(ids: &[String], by_id: &HashMap<String, &PersonView>, gens: usize) -> String {
    ids.iter()
        .filter_map(|id| by_id.get(id))
        .map(|p| format!(r#"<a class="chip" href="/?p={}&amp;g={gens}">{}</a>"#, esc(&p.id), esc(&p.display_name)))
        .collect()
}

pub struct TreeView<'a> {
    pub tree: &'a tree::Tree,
    pub layout: &'a tree::Layout,
    pub by_id: &'a HashMap<String, &'a PersonView>,
    pub rels: &'a [RelationshipRow],
    pub selected: String,
    /// Generations asked for (2, 3 or 4).
    pub gens: usize,
}

/// The home page: the family tree with a panel for the selected person.
pub fn tree_page(menu: &AccountMenu, v: &TreeView) -> String {
    let today = tree::today();
    let relation_of: HashMap<&str, &str> = v
        .tree
        .rows
        .iter()
        .flat_map(|(_, r)| r)
        .map(|n| (n.person_id.as_str(), n.relation.as_str()))
        .collect();
    let mut canvas = String::new();
    for l in &v.layout.lines {
        canvas.push_str(&format!(
            r#"<div class="ln" style="left:{}px;top:{}px;width:{}px;height:{}px"></div>"#,
            l.x, l.y, l.w, l.h
        ));
    }
    for c in &v.layout.cards {
        let Some(p) = v.by_id.get(&c.person_id) else { continue };
        let href = format!("/?p={}&g={}", p.id, v.gens);
        let style = format!("left:{}px;top:{}px", c.x, c.y);
        canvas.push_str(&tree_card(p, relation_of.get(p.id.as_str()).copied().unwrap_or(""), &href, p.id == v.selected, &style));
        if let Some(b) = birthday_soon(p, today) {
            canvas.push_str(&format!(
                r#"<span class="bday" style="left:{}px;top:{}px" title="Birthday soon">{}</span>"#,
                c.x + tree::CARD_W - 74,
                c.y - 22,
                esc(&b)
            ));
        }
    }
    let toggle: String = [2, 3, 4]
        .iter()
        .map(|n| {
            format!(
                r#"<a href="/?p={p}&amp;g={n}"{on}>{n} generations</a>"#,
                p = esc(&v.selected),
                on = if *n == v.gens { r#" class="on" aria-current="true""# } else { "" },
            )
        })
        .collect();
    let hint = if v.rels.is_empty() {
        r#"<p class="notice">Your tree starts with you. Open someone on the <a href="/people">People</a> page and add how they're related, for example “Sam is the child of you”. Link each person to their face in Immich there too.</p>"#
    } else {
        ""
    };

    // Side panel for the selected person.
    let panel = match v.by_id.get(&v.selected) {
        None => String::new(),
        Some(p) => {
            let mut parents = Vec::new();
            let mut partners = Vec::new();
            let mut children = Vec::new();
            let mut siblings = Vec::new();
            for r in v.rels {
                if let Some((other, how)) = r.from_side(&p.id) {
                    // `how` is how p relates to other.
                    match how {
                        people::Relation::ChildOf => parents.push(other),
                        people::Relation::ParentOf => children.push(other),
                        people::Relation::PartnerOf => partners.push(other),
                        people::Relation::SiblingOf => siblings.push(other),
                    }
                }
            }
            let group = |title: &str, ids: &[String], first: bool| {
                if ids.is_empty() {
                    String::new()
                } else {
                    format!(
                        r#"<div class="grp{}"><span>{title}</span><div>{}</div></div>"#,
                        if first { " first" } else { "" },
                        name_chips(ids, v.by_id, v.gens)
                    )
                }
            };
            let groups = [
                ("Parents", &parents),
                ("Partner", &partners),
                ("Children", &children),
                ("Siblings", &siblings),
            ];
            let mut body = String::new();
            let mut first = true;
            for (t, ids) in groups {
                if !ids.is_empty() {
                    body.push_str(&group(t, ids, first));
                    first = false;
                }
            }
            if body.is_empty() {
                body = r#"<p class="muted first" style="margin:0;padding-top:12px;border-top:1px solid #EDF1ED">No relatives added yet.</p>"#.into();
            }
            let sub = lifespan(p).unwrap_or_else(|| relation_of.get(p.id.as_str()).copied().unwrap_or("").to_string());
            let linked = if p.immich_person_id.is_some() {
                r#"<span class="chip blue" style="align-self:flex-start;margin:0">Linked to Immich</span>"#
            } else {
                ""
            };
            format!(
                r#"<aside class="panel" aria-label="Selected person"><div class="who">{face}<div><h2>{name}</h2><span class="muted">{sub}</span></div></div>{linked}{body}
<a class="btn" href="/people/{id}">Open profile</a><a class="btn outline" href="/people/{id}#relationships">Add a relative</a></aside>"#,
                face = face(p, "face"),
                name = esc(&p.display_name),
                sub = esc(&sub),
                id = esc(&p.id),
            )
        }
    };

    let unconnected = if v.tree.unconnected.is_empty() {
        String::new()
    } else {
        let cards: String = v
            .tree
            .unconnected
            .iter()
            .filter_map(|id| v.by_id.get(id))
            .map(|p| tree_card(p, "Not connected yet", &format!("/people/{}#relationships", p.id), false, ""))
            .collect();
        format!(
            r#"<section class="box"><h2>Not connected to you yet</h2><p class="muted">Open someone and add how they're related to place them in the tree.</p><div class="loose">{cards}</div></section>"#
        )
    };
    let count = v.by_id.len();
    format!(
        r#"{head}{top}<main>
<div class="tree-head"><div><h1>Family tree</h1><p class="subtitle">{count} {noun} in your tree</p></div>
<div class="legend"><span class="k"><span class="sw-sel"></span>Selected</span><span class="k"><span class="sw-bd"></span>Birthday soon</span><nav class="toggle" aria-label="Generations shown">{toggle}</nav></div></div>
{hint}
<div class="tree-row"><div class="tree-wrap"><div class="canvas" style="width:{w}px;height:{h}px">{canvas}</div></div>{panel}</div>
{unconnected}
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "tree"),
        noun = if count == 1 { "person" } else { "people" },
        w = v.layout.width,
        h = v.layout.height,
        foot = FOOT,
    )
}

fn toggle_form(action: &str, private: bool, text: &str) -> String {
    format!(
        r#"<form class="inline" method="post" action="{action}"><input type="hidden" name="private" value="{v}"><button type="submit">{text}</button></form>"#,
        action = esc(action),
        v = if private { "1" } else { "0" },
        text = esc(text),
    )
}

fn kind_label(kind: &str, label: &str) -> String {
    let name = people::kind(kind).map(|k| k.label).unwrap_or(kind);
    if kind == "custom" && !label.is_empty() {
        esc(label)
    } else if label.is_empty() {
        esc(name)
    } else {
        format!("{} <span class=\"muted\">({})</span>", esc(name), esc(label))
    }
}

pub fn people(
    menu: &AccountMenu,
    list: &[PersonView],
    private_kinds: &HashSet<String>,
    notice: Option<&str>,
    query: &str,
) -> String {
    let q = query.trim().to_lowercase();
    let list: Vec<&PersonView> = list
        .iter()
        .filter(|p| q.is_empty() || p.display_name.to_lowercase().contains(&q))
        .collect();
    let notice = notice
        .map(|n| format!(r#"<p class="notice" role="status">{}</p>"#, esc(n)))
        .unwrap_or_default();

    let mut kinds = String::new();
    for k in people::KINDS {
        let private = private_kinds.contains(k.id);
        kinds.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(k.label),
            if private { r#"<span class="tag">Private for everyone</span>"# } else { "" },
            toggle_form(
                &format!("/privacy/{}", k.id),
                !private,
                if private { "Stop hiding" } else { "Hide for everyone" },
            ),
        ));
    }

    let mut people_html = String::new();
    if list.is_empty() {
        people_html.push_str(if q.is_empty() {
            "<p class=\"muted\">No people yet. Import contacts above.</p>"
        } else {
            "<p class=\"muted\">No one matches that name.</p>"
        });
    }
    for p in &list {
        people_html.push_str(&format!(
            r#"<section class="box" id="p-{id}"><h3 style="margin-top:0"><a href="/people/{id}">{name}</a>{you}</h3><table>{rows}</table><details class="add"><summary>Add a detail</summary>{add}</details></section>"#,
            id = esc(&p.id),
            add = add_field_form(&p.id, "people"),
            name = esc(&p.display_name),
            you = if p.is_self { r#" <span class="muted">(you)</span>"# } else { "" },
            rows = field_rows(p, false),
        ));
    }
    format!(
        r#"{head}{top}<main class="narrow"><h1>People</h1>{notice}{search}
<section class="box"><h2>Add people</h2>
<form method="post" action="/import" enctype="multipart/form-data">
<label>Import contacts (vCard .vcf from Contacts: File → Export → Export vCard)
<input type="file" name="file" accept=".vcf,text/vcard,text/x-vcard" multiple required></label>
<button type="submit">Import</button>
</form>
<p class="muted">Importing the same contacts again updates them instead of adding duplicates; details you typed in are kept. Photos aren't imported; faces come from Immich. Open a person to link their face and add relationships.</p>
<details class="add"><summary>Or add someone by hand</summary>
<form method="post" action="/people/new"><label>Name<input name="name" required maxlength="200" autocomplete="off"></label><button type="submit">Add person</button></form>
</details></section>
<section class="box" id="private-for-everyone">
<h2>Private for everyone</h2>
<p class="muted">A hidden kind is never shown to anyone you share with, for every person in your tree. You can also make a single field private on one person below. A field is hidden if either applies. You always see everything.</p>
<table>{kinds}</table>
</section>
<h2 style="margin-top:40px">{count} {noun}</h2>
{people_html}
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "people"),
        count = list.len(),
        noun = if list.len() == 1 { "person" } else { "people" },
        search = if q.is_empty() {
            String::new()
        } else {
            format!(r#"<p class="subtitle">Showing people matching “{}”. <a href="/people">Show everyone</a></p>"#, esc(query.trim()))
        },
        foot = FOOT,
    )
}

/// Field rows with privacy buttons. `on_person`: shown on the person's own page
/// (buttons return there), else on the People page.
fn field_rows(p: &PersonView, on_person: bool) -> String {
    let from = if on_person { "person" } else { "people" };
    let back_input = format!(r#"<input type="hidden" name="from" value="{from}">"#);
    let pid = esc(&p.id);
    let mut rows = String::new();
    for f in &p.fields {
            let status = match (f.private_everywhere, f.private_here) {
                (true, _) => r#"<span class="tag">Private: hidden for everyone</span>"#,
                (false, true) => r#"<span class="tag">Private</span>"#,
                (false, false) => "",
            };
            let button = if f.private_everywhere {
            String::new()
        } else {
            toggle_form(
                &format!("/people/{}/fields/{}/private", p.id, f.id),
                !f.private_here,
                if f.private_here { "Make shareable" } else { "Make private" },
            )
            .replace(r#"<button"#, &format!("{back_input}<button"))
        };
        let button = if f.manual {
            format!(
                r#"{button} <form class="inline" method="post" action="/people/{pid}/fields/{id}/delete">{back_input}<button type="submit">Remove</button></form>"#,
                id = f.id,
            )
        } else {
            button
        };
        rows.push_str(&format!(
            r#"<tr id="f-{pid}-{id}"><td>{kind}</td><td>{value}</td><td>{status}</td><td>{button}</td></tr>"#,
            id = f.id,
            kind = kind_label(&f.kind, &f.label),
            value = esc(&f.value).replace('\n', "<br>"),
        ));
    }
    if rows.is_empty() {
        rows.push_str(r#"<tr><td class="muted">No details yet.</td></tr>"#);
    }
    rows
}

/// Type in a detail. `from`: "person" or "people", the page to return to.
fn add_field_form(person_id: &str, from: &str) -> String {
    let options: String = people::KINDS
        .iter()
        .map(|k| format!(r#"<option value="{}">{}</option>"#, k.id, esc(k.label)))
        .collect();
    format!(
        r#"<form class="add-field" method="post" action="/people/{person_id}/fields"><input type="hidden" name="from" value="{from}">
<label>Kind<select name="kind">{options}</select></label>
<label>Label <span class="muted">(optional, e.g. “Work”; for Other, the field's name, e.g. “Shoe size”)</span><input name="label" maxlength="100" autocomplete="off"></label>
<label>Value<textarea name="value" rows="2" maxlength="4000" required></textarea></label>
<button type="submit">Add detail</button></form>"#,
        from = esc(from),
    )
}

fn suggested(display: &str, immich_name: &str) -> bool {
    let first = |s: &str| s.split_whitespace().next().unwrap_or("").to_lowercase();
    !immich_name.is_empty()
        && (immich_name.eq_ignore_ascii_case(display) || first(immich_name) == first(display))
}

pub fn person(
    menu: &AccountMenu,
    p: &PersonView,
    everyone: &[PersonView],
    names: &HashMap<String, &str>,
    rels: &[RelationshipRow],
    faces: &Result<Vec<ImmichPerson>, String>,
    entries: &[EntryView],
    notice: Option<&str>,
) -> String {
    let name = esc(&p.display_name);
    let journal_rows: String = entries
        .iter()
        .rev()
        .map(|e| {
            format!(
                r#"<li><span class="when">{date}</span> <a href="{href}">{title}</a>{n}</li>"#,
                date = esc(&journal::long_date(&e.doc.date)),
                href = esc(&day_href(&e.doc.date, Some(&p.id))),
                title = esc(&entry_title(e)),
                n = match e.doc.photos.len() {
                    0 => String::new(),
                    1 => r#" <span class="muted">· 1 photo</span>"#.to_string(),
                    n => format!(r#" <span class="muted">· {n} photos</span>"#),
                },
            )
        })
        .collect();
    let journal_block = format!(
        r#"<section class="box" id="journal"><h2>Journal</h2>{list}<p><a class="btn orange" href="/journal/new?d={today}&amp;p={pid}">New entry about {name}</a> <a class="btn outline" href="/journal?p={pid}">Open calendar</a></p></section>"#,
        list = if journal_rows.is_empty() { "<p class=\"muted\">No stories yet.</p>".to_string() } else { format!(r#"<ul class="jlist">{journal_rows}</ul>"#) },
        today = journal::today(),
        pid = esc(&p.id),
    );
    let notice = notice
        .map(|n| format!(r#"<p class="err" role="alert">{}</p>"#, esc(n)))
        .unwrap_or_default();

    // --- Immich face ---
    let current = match &p.immich_person_id {
        Some(_) => format!(
            r#"<p>{face} Linked to this face in Immich.</p><form class="inline" method="post" action="/people/{id}/immich/unlink"><button type="submit">Unlink</button></form>"#,
            face = face(p, "face small-face"),
            id = p.id,
        ),
        None => "<p class=\"muted\">Not linked to a face yet. Pick their face below.</p>".to_string(),
    };
    let picker = match faces {
        Err(msg) => format!(r#"<p class="err">{}</p>"#, esc(msg)),
        Ok(list) if list.is_empty() => {
            "<p class=\"muted\">Immich hasn't found any faces yet. Faces appear once Immich has scanned your photos.</p>".to_string()
        }
        Ok(list) => {
            let mut sorted: Vec<&ImmichPerson> = list.iter().collect();
            sorted.sort_by_key(|f| (!suggested(&p.display_name, &f.name), f.name.is_empty(), f.name.to_lowercase()));
            let linked_elsewhere: HashMap<&str, &str> = everyone
                .iter()
                .filter(|o| o.id != p.id)
                .filter_map(|o| o.immich_person_id.as_deref().map(|i| (i, o.display_name.as_str())))
                .collect();
            let mut out = String::from(r#"<div class="faces">"#);
            for f in sorted {
                let label = if f.name.is_empty() { "Unnamed".to_string() } else { f.name.clone() };
                let note = if p.immich_person_id.as_deref() == Some(f.id.as_str()) {
                    "Linked".to_string()
                } else if let Some(other) = linked_elsewhere.get(f.id.as_str()) {
                    format!("Linked to {other}")
                } else if suggested(&p.display_name, &f.name) {
                    "Suggested".to_string()
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    r#"<form class="facepick" method="post" action="/people/{pid}/immich"><input type="hidden" name="immich_person_id" value="{fid}"><button type="submit" title="Link {pname} to this face"><img src="/immich/people/{fid}/thumbnail" alt="" loading="lazy"><span>{label}</span><span class="rel">{note}</span></button></form>"#,
                    pid = p.id,
                    fid = esc(&f.id),
                    pname = name,
                    label = esc(&label),
                    note = esc(&note),
                ));
            }
            out.push_str("</div>");
            out
        }
    };

    // --- Relationships ---
    let mut rel_rows = String::new();
    for r in rels {
        if let Some((other, how)) = r.from_side(&p.id) {
            let other_name = names.get(&other).copied().unwrap_or("someone");
            rel_rows.push_str(&format!(
                r#"<tr><td>{name} is the <strong>{how}</strong> of <a href="/people/{other}">{oname}</a></td><td><form class="inline" method="post" action="/people/{pid}/relationships/delete"><input type="hidden" name="relation" value="{how}"><input type="hidden" name="other" value="{other}"><button type="submit">Remove</button></form></td></tr>"#,
                how = how.phrase(),
                other = esc(&other),
                oname = esc(other_name),
                pid = esc(&p.id),
            ));
        }
    }
    if rel_rows.is_empty() {
        rel_rows.push_str(r#"<tr><td class="muted">No relationships yet.</td></tr>"#);
    }
    let options: String = everyone
        .iter()
        .filter(|o| o.id != p.id)
        .map(|o| {
            format!(
                r#"<option value="{}">{}{}</option>"#,
                o.id,
                esc(&o.display_name),
                if o.is_self { " (you)" } else { "" }
            )
        })
        .collect();
    let add_form = if options.is_empty() {
        "<p class=\"muted\">Import more people to connect them.</p>".to_string()
    } else {
        format!(
            r#"<form class="rel-add" method="post" action="/people/{pid}/relationships">{name} is the
<select name="relation" aria-label="relationship"><option value="parent">parent</option><option value="child">child</option><option value="partner">partner</option><option value="sibling">sibling</option></select>
of <select name="other" aria-label="person">{options}</select>
<button type="submit">Add</button></form>"#,
            pid = p.id,
        )
    };

    format!(
        r#"{head}{top}<main class="narrow"><h1 class="person-title" style="display:flex;align-items:center">{face} {name}{you}</h1>{notice}
<section class="box" id="relationships"><h2>Relationships</h2><table>{rel_rows}</table>{add_form}</section>
{journal_block}
<section class="box" id="immich"><h2>Face in Immich</h2>{current}{picker}</section>
<section class="box" id="details"><h2>Details</h2><table>{fields}</table><h4>Add a detail</h4>{add}</section>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "people"),
        face = face(p, "face"),
        you = if p.is_self { r#" <span class="muted">(you)</span>"# } else { "" },
        fields = field_rows(p, true),
        add = add_field_form(&p.id, "person"),
        foot = FOOT,
    )
}


// ---------------------------------------------------------------- journal

/// "/journal?m=2026-12&d=2026-12-07&p=<person>".
fn day_href(date: &str, only: Option<&str>) -> String {
    let mut h = format!("/journal?m={}&d={date}", date.get(..7).unwrap_or(""));
    if let Some(p) = only {
        h.push_str(&format!("&p={p}"));
    }
    h
}

fn entry_title(e: &EntryView) -> String {
    if !e.doc.title.is_empty() {
        return e.doc.title.clone();
    }
    let first = e.doc.story.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if first.is_empty() {
        "Untitled".to_string()
    } else if first.chars().count() > 60 {
        format!("{}…", first.chars().take(60).collect::<String>().trim_end())
    } else {
        first.to_string()
    }
}

/// Plain text story as paragraphs: blank lines split paragraphs, single line breaks stay.
fn story_html(story: &str) -> String {
    story
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| format!("<p>{}</p>", esc(p).replace('\n', "<br>")))
        .collect()
}

fn asset_img(id: &str) -> String {
    format!(r#"<img src="/immich/assets/{id}/thumbnail" alt="" loading="lazy">"#, id = esc(id))
}

pub struct JournalView<'a> {
    pub month: journal::Month,
    /// The day shown on the right, `YYYY-MM-DD`.
    pub selected: String,
    pub today: String,
    /// Only this person's entries.
    pub only: Option<&'a PersonView>,
    pub people: &'a [PersonView],
    /// Every entry in view (all months), oldest first.
    pub entries: &'a [EntryView],
    pub notice: Option<&'a str>,
}

pub fn journal_page(menu: &AccountMenu, v: &JournalView) -> String {
    let only = v.only.map(|p| p.id.as_str());
    let by_id: HashMap<&str, &PersonView> = v.people.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut by_day: HashMap<&str, Vec<&EntryView>> = HashMap::new();
    for e in v.entries {
        by_day.entry(e.doc.date.as_str()).or_default().push(e);
    }
    let m = v.month;
    let month_href = |mm: journal::Month| {
        let mut h = format!("/journal?m={}", mm.key());
        if let Some(p) = only {
            h.push_str(&format!("&p={p}"));
        }
        esc(&h)
    };

    // Calendar grid.
    let mut grid = String::from("<table><thead><tr>");
    for d in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] {
        grid.push_str(&format!("<th>{d}</th>"));
    }
    grid.push_str("</tr></thead><tbody>");
    for week in m.weeks() {
        grid.push_str("<tr>");
        for cell in week {
            let Some(day) = cell else {
                grid.push_str("<td></td>");
                continue;
            };
            let date = m.date(day);
            let list = by_day.get(date.as_str());
            let count = list.map_or(0, Vec::len);
            let photo = list.and_then(|l| l.iter().find_map(|e| e.doc.photos.first()));
            let mut class = String::from("day");
            if count > 0 {
                class.push_str(" has");
            }
            if photo.is_some() {
                class.push_str(" photo");
            }
            if date == v.today {
                class.push_str(" today");
            }
            if date == v.selected {
                class.push_str(" sel");
            }
            let style = photo
                .map(|id| format!(r#" style="background-image:linear-gradient(#0003,#0003),url('/immich/assets/{}/thumbnail')""#, esc(id)))
                .unwrap_or_default();
            let label = format!(
                "{}{}",
                journal::long_date(&date),
                match count {
                    0 => String::new(),
                    1 => ", 1 entry".to_string(),
                    n => format!(", {n} entries"),
                }
            );
            grid.push_str(&format!(
                r#"<td><a class="{class}" href="{href}"{style} aria-label="{label}"{cur}><span class="n">{day}</span>{cnt}</a></td>"#,
                href = esc(&day_href(&date, only)),
                label = esc(&label),
                cur = if date == v.selected { r#" aria-current="date""# } else { "" },
                cnt = if count > 0 { format!(r#"<span class="cnt">{count}</span>"#) } else { String::new() },
            ));
        }
        grid.push_str("</tr>");
    }
    grid.push_str("</tbody></table>");

    // This month at a glance.
    let key = m.key();
    let month_items: String = v
        .entries
        .iter()
        .filter(|e| e.doc.date.starts_with(&key))
        .map(|e| {
            format!(
                r#"<li><span class="when">{d}</span><a href="{href}">{t}</a>{who}</li>"#,
                d = esc(&e.doc.date[8..10].trim_start_matches('0')),
                href = esc(&day_href(&e.doc.date, only)),
                t = esc(&entry_title(e)),
                who = if only.is_some() { String::new() } else { format!(r#" <span class="muted">· {}</span>"#, esc(&e.person_name)) },
            )
        })
        .collect();
    let month_list = if month_items.is_empty() {
        r#"<p class="muted" style="margin:12px 0 4px">Nothing written this month yet. Pick a day to start.</p>"#.to_string()
    } else {
        format!(r#"<ul class="month-list">{month_items}</ul>"#)
    };

    // The selected day.
    let new_href = {
        let mut h = format!("/journal/new?d={}", v.selected);
        if let Some(p) = only {
            h.push_str(&format!("&p={p}"));
        }
        h
    };
    let mut day_entries = String::new();
    for e in by_day.get(v.selected.as_str()).map(Vec::as_slice).unwrap_or(&[]) {
        let chip = match by_id.get(e.person_id.as_str()) {
            Some(p) => format!(
                r#"<a class="who-chip" href="/people/{id}">{f}{n}</a>"#,
                id = esc(&p.id),
                f = face(p, "face"),
                n = esc(&p.display_name)
            ),
            None => format!(r#"<span class="who-chip">{}</span>"#, esc(&e.person_name)),
        };
        let photos: String = e
            .doc
            .photos
            .iter()
            .map(|id| {
                format!(
                    r#"<a href="/immich/assets/{id}/thumbnail?size=preview" target="_blank" rel="noopener">{img}</a>"#,
                    id = esc(id),
                    img = asset_img(id)
                )
            })
            .collect();
        day_entries.push_str(&format!(
            r#"<article class="entry" id="e-{id}">{chip}<h3>{title}</h3><div class="story">{story}</div>{photos}<p><a class="btn outline small" href="/journal/{pid}/{id}/edit">Edit</a></p></article>"#,
            id = esc(&e.id),
            pid = esc(&e.person_id),
            title = esc(&entry_title(e)),
            story = story_html(&e.doc.story),
            photos = if photos.is_empty() { String::new() } else { format!(r#"<div class="photos">{photos}</div>"#) },
        ));
    }
    if day_entries.is_empty() {
        day_entries = r#"<p class="muted">Nothing written for this day yet.</p>"#.to_string();
    }

    // Whose journal.
    let mut options = format!(r#"<option value=""{}>Everyone</option>"#, if only.is_none() { " selected" } else { "" });
    for p in v.people {
        options.push_str(&format!(
            r#"<option value="{id}"{sel}>{n}{you}</option>"#,
            id = esc(&p.id),
            sel = if Some(p.id.as_str()) == only { " selected" } else { "" },
            n = esc(&p.display_name),
            you = if p.is_self { " (you)" } else { "" },
        ));
    }
    let subtitle = match v.only {
        Some(p) => format!("Stories about {}", esc(&p.display_name)),
        None => "Stories from your family, day by day".to_string(),
    };

    format!(
        r#"{head}{top}<main>
<div class="tree-head"><div><h1>Journal</h1><p class="subtitle">{subtitle}</p></div>
<form class="filter" method="get" action="/journal"><input type="hidden" name="m" value="{mkey}"><input type="hidden" name="d" value="{sel}"><label for="jp" class="muted">Whose stories</label><select id="jp" name="p" onchange="this.form.submit()">{options}</select><noscript><button type="submit" class="small">Show</button></noscript></form></div>
{notice}
<div class="jrow">
<section class="cal" aria-label="Calendar"><div class="cal-head"><a href="{prev}" aria-label="Previous month">‹</a><h2>{mname}</h2><a href="{next}" aria-label="Next month">›</a></div>
{grid}{month_list}<p style="margin:8px 0 0"><a href="{todayh}" class="muted">Go to today</a></p></section>
<section class="dayview" aria-live="polite"><div class="dh"><div><span class="when">{wday}</span><h2>{long}</h2></div><a class="btn orange" href="{new}">New entry</a></div>
{day_entries}</section>
</div>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "journal"),
        notice = v.notice.map(|n| format!(r#"<p class="notice" role="status">{}</p>"#, esc(n))).unwrap_or_default(),
        mkey = esc(&m.key()),
        sel = esc(&v.selected),
        prev = month_href(m.prev()),
        next = month_href(m.next()),
        mname = esc(&m.name()),
        todayh = esc(&day_href(&v.today, only)),
        wday = journal::weekday_name(&v.selected),
        long = esc(&journal::long_date(&v.selected)),
        new = esc(&new_href),
        foot = FOOT,
    )
}

/// Photos the entry form offers.
pub struct PhotoChoices {
    /// Taken on the entry's day.
    pub day: Result<Vec<Asset>, String>,
    /// With the person's linked Immich face: (their name, photos). None if not linked.
    pub person: Option<(String, Result<Vec<Asset>, String>)>,
}

pub struct EntryForm<'a> {
    /// (person id, entry id) when editing.
    pub editing: Option<(&'a str, &'a str)>,
    /// Who it's about.
    pub person: &'a str,
    pub people: &'a [PersonView],
    pub doc: &'a store::EntryDoc,
    pub photos: &'a PhotoChoices,
    pub error: Option<&'a str>,
}

fn photo_boxes(list: &[Asset], chosen: &[String], shown: &mut HashSet<String>) -> String {
    let mut out = String::new();
    for a in list {
        if !shown.insert(a.id.clone()) {
            continue;
        }
        out.push_str(&format!(
            r#"<label title="{when}"><input type="checkbox" name="photo" value="{id}"{chk}>{img}{vid}</label>"#,
            when = esc(&a.local_date_time.get(..16).unwrap_or("").replace('T', " ")),
            id = esc(&a.id),
            chk = if chosen.contains(&a.id) { " checked" } else { "" },
            img = asset_img(&a.id),
            vid = if a.kind == "VIDEO" { r#"<span class="vid">Video</span>"# } else { "" },
        ));
    }
    out
}

pub fn entry_form(menu: &AccountMenu, f: &EntryForm) -> String {
    let d = f.doc;
    let mut shown: HashSet<String> = HashSet::new();
    // Photos already in the entry come first, checked.
    let chosen_assets: Vec<Asset> =
        d.photos.iter().map(|id| Asset { id: id.clone(), local_date_time: String::new(), kind: String::new() }).collect();
    let chosen = photo_boxes(&chosen_assets, &d.photos, &mut shown);
    let day = match &f.photos.day {
        Ok(list) => {
            let boxes = photo_boxes(list, &d.photos, &mut shown);
            if list.is_empty() {
                format!(r#"<p class="muted">No photos in Immich from {}.</p>"#, esc(&journal::long_date(&d.date)))
            } else if boxes.is_empty() {
                String::new()
            } else {
                format!(r#"<h4>Taken on {}</h4><div class="pick">{boxes}</div>"#, esc(&journal::long_date(&d.date)))
            }
        }
        Err(e) => format!(r#"<p class="err">{}</p>"#, esc(e)),
    };
    let person = match &f.photos.person {
        None => String::new(),
        Some((name, Err(e))) => format!(r#"<p class="err">Photos with {}: {}</p>"#, esc(name), esc(e)),
        Some((name, Ok(list))) => {
            let boxes = photo_boxes(list, &d.photos, &mut shown);
            if boxes.is_empty() {
                String::new()
            } else {
                format!(
                    r#"<details class="add"><summary>Photos with {n} (newest {c})</summary><div class="pick">{boxes}</div></details>"#,
                    n = esc(name),
                    c = list.len()
                )
            }
        }
    };
    let chosen_block = if chosen.is_empty() {
        String::new()
    } else {
        format!(r#"<h4>In this entry</h4><div class="pick">{chosen}</div>"#)
    };
    let options: String = f
        .people
        .iter()
        .map(|p| {
            format!(
                r#"<option value="{id}"{sel}>{n}{you}</option>"#,
                id = esc(&p.id),
                sel = if p.id == f.person { " selected" } else { "" },
                n = esc(&p.display_name),
                you = if p.is_self { " (you)" } else { "" },
            )
        })
        .collect();
    let (action, heading, cancel, delete) = match f.editing {
        Some((pid, id)) => (
            format!("/journal/{}/{}", esc(pid), esc(id)),
            "Edit entry",
            esc(&format!("{}#e-{id}", day_href(&d.date, None))),
            format!(
                r#"<form method="post" action="/journal/{pid}/{id}/delete" style="margin-top:24px" onsubmit="return confirm('Delete this entry? This can\'t be undone.')"><button type="submit" class="outline">Delete this entry</button></form>"#,
                pid = esc(pid),
                id = esc(id)
            ),
        ),
        None => ("/journal".to_string(), "New entry", esc(&day_href(&d.date, None)), String::new()),
    };
    format!(
        r#"{head}{top}<main class="narrow"><div class="box">
<h1>{heading}</h1>{err}
<form method="post" action="{action}" style="margin-top:20px">
<label>Who is it about<select name="person">{options}</select></label>
<label>Day<input type="date" name="date" required value="{date}"></label>
<label>Title<input name="title" maxlength="200" value="{title}" placeholder="Optional"></label>
<label>Story<textarea name="story" rows="10" placeholder="What happened?">{story}</textarea></label>
<h3>Photos from Immich</h3><p class="muted">Tick the photos this story is about. Photos come from the day above; change the day and save to see that day's photos here.</p>
{chosen_block}{day}{person}
<button type="submit">Save</button> <a class="btn outline" href="{cancel}">Cancel</a>
</form>{delete}</div>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "journal"),
        err = error_block(f.error),
        date = esc(&d.date),
        title = esc(&d.title),
        story = esc(&d.story),
        foot = FOOT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html() {
        assert_eq!(esc(r#"<a href="x">'&'</a>"#), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;");
        let page = login(Some("<script>"), "\"><script>");
        assert!(!page.contains("<script>"));
    }
}
