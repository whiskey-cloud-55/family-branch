//! Minimal server-rendered pages. Every value from outside goes through `esc`.

use crate::{
    db::Account,
    immich::ImmichPerson,
    people::{self, PersonView, RelationshipRow},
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
body{font:16px/1.5 system-ui,sans-serif;max-width:46rem;margin:4rem auto;padding:0 1rem;color:#222;background:#fff}
label{display:block}input,button{font:inherit;padding:.5rem;width:100%;box-sizing:border-box;margin:.25rem 0 .75rem}
button{cursor:pointer}button.small,form.inline button{width:auto;padding:.2rem .6rem;margin:0}form.inline{display:inline;margin:0}
table{border-collapse:collapse;width:100%}td,th{padding:.35rem .4rem;border-bottom:1px solid #8884;text-align:left;vertical-align:top}.tag{font-size:.8rem;padding:.05rem .4rem;border-radius:.6rem;background:#b0002022;white-space:nowrap}nav{margin-bottom:1rem}
.tree{border:1px solid #8884;border-radius:.8rem;padding:.5rem 1rem}.gen{display:flex;flex-wrap:wrap;justify-content:center;gap:1rem;padding:1rem 0}.tree .gen+.gen{border-top:1px dashed #8886}
.card{display:flex;flex-direction:column;align-items:center;width:7.5rem;text-align:center;text-decoration:none;color:inherit}.card .name{font-weight:600;line-height:1.2;margin-top:.3rem}.rel{font-size:.8rem;color:#777}
.face{width:5rem;height:5rem;border-radius:50%;object-fit:cover;background:#8883;display:inline-flex;align-items:center;justify-content:center;font-size:1.6rem;vertical-align:middle}.small-face{width:2.5rem;height:2.5rem;font-size:1rem}.person-title .face{width:3.5rem;height:3.5rem;font-size:1.3rem;margin-right:.4rem}
.faces{display:flex;flex-wrap:wrap;gap:.6rem}.facepick{margin:0}.facepick button{width:6.5rem;margin:0;padding:.4rem;display:flex;flex-direction:column;align-items:center;gap:.2rem;background:none;border:1px solid #8885;border-radius:.6rem;color:inherit}.facepick img{width:4.5rem;height:4.5rem;border-radius:50%;object-fit:cover;background:#8883}
.rel-add select{font:inherit;padding:.3rem;margin:0 .2rem}.rel-add button{width:auto;margin-left:.3rem}.notice{padding:.6rem .8rem;border-left:4px solid #2a7;background:#2a71}.err{color:#b00020}.muted{color:#666;font-size:.9rem}section{margin-top:2rem}
@media(prefers-color-scheme:dark){body{background:#111;color:#ddd}.muted{color:#999}.err{color:#ff8a80}}
</style></head><body><h1>Family Branch</h1>"#;

const FOOT: &str = "</body></html>";

fn error_block(error: Option<&str>) -> String {
    error
        .map(|e| format!(r#"<p class="err" role="alert">{}</p>"#, esc(e)))
        .unwrap_or_default()
}

pub fn login(error: Option<&str>, email: &str) -> String {
    format!(
        r#"{head}<p>Sign in with your Immich account.</p>{err}
<form method="post" action="/login">
<label>Email<input name="email" type="email" autocomplete="username" required value="{email}"></label>
<label>Password<input name="password" type="password" autocomplete="current-password" required></label>
<button type="submit">Sign in</button>
</form>
<p class="muted">The first time you sign in, Family Branch creates its own read-only key in Immich, named “Family Branch”. Your password is used once to do that and is never stored. You can revoke the key at any time in Immich under Account Settings → API Keys.</p>
{foot}"#,
        head = HEAD,
        err = error_block(error),
        email = esc(email),
        foot = FOOT,
    )
}

pub fn home(account: &Account, connected: bool, error: Option<&str>, main: &str) -> String {
    let status = if connected {
        "Connected to Immich with a read-only key named “Family Branch”."
    } else {
        "Not connected to Immich: no key is stored. Sign out and sign in again to reconnect."
    };
    format!(
        r#"{head}<nav><a href="/people">People</a> · signed in as <strong>{name}</strong> ({email})</nav>{err}
{main}
<section>
<h2>Account</h2>
<p class="muted">{status}</p>
<form method="post" action="/logout"><button type="submit">Sign out</button></form>
<h3>Disconnect from Immich</h3>
<p class="muted">Revokes Family Branch's key in Immich, deletes it here, and signs you out everywhere. Enter your Immich password to confirm.</p>
<form method="post" action="/disconnect">
<label>Immich password<input name="password" type="password" autocomplete="current-password" required></label>
<button type="submit">Disconnect</button>
</form>
</section>
{foot}"#,
        head = HEAD,
        name = esc(&account.name),
        email = esc(&account.email),
        status = status,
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

/// A round face: the linked Immich thumbnail, or initials.
fn face(person: &PersonView, class: &str) -> String {
    match &person.immich_person_id {
        Some(iid) => format!(
            r#"<img class="{class}" src="/immich/people/{iid}/thumbnail" alt="" loading="lazy">"#,
            class = class,
            iid = esc(iid),
        ),
        None => format!(
            r#"<span class="{class} initials" aria-hidden="true">{}</span>"#,
            esc(&initials(&person.display_name)),
            class = class,
        ),
    }
}

fn card(person: &PersonView, relation: &str) -> String {
    format!(
        r#"<a class="card" href="/people/{id}">{face}<span class="name">{name}</span><span class="rel">{rel}</span></a>"#,
        id = person.id,
        face = face(person, "face"),
        name = esc(&person.display_name),
        rel = esc(relation),
    )
}

pub fn tree_section(
    t: &tree::Tree,
    by_id: &HashMap<i64, &PersonView>,
    no_relationships: bool,
) -> String {
    let mut rows = String::new();
    for (_, nodes) in &t.rows {
        let cards: String = nodes
            .iter()
            .filter_map(|n| by_id.get(&n.person_id).map(|p| card(p, &n.relation)))
            .collect();
        rows.push_str(&format!(r#"<div class="gen">{cards}</div>"#));
    }
    let hint = if no_relationships {
        r#"<p class="notice">Your tree starts with you. Open someone on the <a href="/people">People</a> page and add how they're related, e.g. “Avery is the child of you”. Link each person to their face in Immich there too.</p>"#
    } else {
        ""
    };
    let unconnected = if t.unconnected.is_empty() {
        String::new()
    } else {
        let cards: String = t
            .unconnected
            .iter()
            .filter_map(|id| by_id.get(id).map(|p| card(p, "Not linked yet")))
            .collect();
        format!(
            r#"<h3>Not connected to you yet</h3><p class="muted">Add a relationship on their page to place them in the tree.</p><div class="gen loose">{cards}</div>"#
        )
    };
    format!(r#"<section id="tree"><h2>Your family tree</h2>{hint}<div class="tree">{rows}</div>{unconnected}</section>"#)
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
    if label.is_empty() {
        esc(name)
    } else {
        format!("{} <span class=\"muted\">({})</span>", esc(name), esc(label))
    }
}

pub fn people(
    account: &Account,
    list: &[PersonView],
    private_kinds: &HashSet<String>,
    notice: Option<&str>,
) -> String {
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
        people_html.push_str("<p class=\"muted\">No people yet. Import contacts above.</p>");
    }
    for p in list {
        people_html.push_str(&format!(
            r#"<section id="p{id}"><h3><a href="/people/{id}">{name}</a>{you}</h3><table>{rows}</table></section>"#,
            id = p.id,
            name = esc(&p.display_name),
            you = if p.is_self { r#" <span class="muted">(you)</span>"# } else { "" },
            rows = field_rows(p, None),
        ));
    }
    format!(
        r#"{head}<nav><a href="/">← Family tree</a> · signed in as {who}</nav>
<h2>People</h2>{notice}
<form method="post" action="/import" enctype="multipart/form-data">
<label>Import contacts (vCard .vcf from Contacts: File → Export → Export vCard)
<input type="file" name="file" accept=".vcf,text/vcard,text/x-vcard" multiple required></label>
<button type="submit">Import</button>
</form>
<p class="muted">Importing the same contacts again updates them instead of adding duplicates. Photos aren't imported; faces come from Immich. Open a person to link their face and add relationships.</p>
<section id="private-for-everyone">
<h2>Private for everyone</h2>
<p class="muted">A hidden kind is never shown to anyone you share with, for every person in your tree. You can also make a single field private on one person below. A field is hidden if either applies. You always see everything.</p>
<table>{kinds}</table>
</section>
<h2>{count} {noun}</h2>
{people_html}
{foot}"#,
        head = HEAD,
        who = esc(&account.name),
        count = list.len(),
        noun = if list.len() == 1 { "person" } else { "people" },
        foot = FOOT,
    )
}

/// Field rows with privacy buttons. `back`: person page to return to after a toggle.
fn field_rows(p: &PersonView, back: Option<i64>) -> String {
    let back_input = back
        .map(|b| format!(r#"<input type="hidden" name="back" value="{b}">"#))
        .unwrap_or_default();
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
                &format!("/people/fields/{}/private", f.id),
                !f.private_here,
                if f.private_here { "Make shareable" } else { "Make private" },
            )
            .replace(r#"<button"#, &format!("{back_input}<button"))
        };
        rows.push_str(&format!(
            r#"<tr id="f{id}"><td>{kind}</td><td>{value}</td><td>{status}</td><td>{button}</td></tr>"#,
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

fn suggested(display: &str, immich_name: &str) -> bool {
    let first = |s: &str| s.split_whitespace().next().unwrap_or("").to_lowercase();
    !immich_name.is_empty()
        && (immich_name.eq_ignore_ascii_case(display) || first(immich_name) == first(display))
}

pub fn person(
    p: &PersonView,
    everyone: &[PersonView],
    names: &HashMap<i64, &str>,
    rels: &[RelationshipRow],
    faces: &Result<Vec<ImmichPerson>, String>,
    notice: Option<&str>,
) -> String {
    let name = esc(&p.display_name);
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
        if let Some((other, how)) = r.from_side(p.id) {
            let other_name = names.get(&other).copied().unwrap_or("someone");
            rel_rows.push_str(&format!(
                r#"<tr><td>{name} is the <strong>{how}</strong> of <a href="/people/{other}">{oname}</a></td><td><form class="inline" method="post" action="/relationships/{rid}/delete"><input type="hidden" name="back" value="{pid}"><button type="submit">Remove</button></form></td></tr>"#,
                how = how.phrase(),
                oname = esc(other_name),
                rid = r.id,
                pid = p.id,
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
        r#"{head}<nav><a href="/">← Family tree</a> · <a href="/people">People</a></nav>
<h2 class="person-title">{face} {name}{you}</h2>{notice}
<section id="relationships"><h3>Relationships</h3><table>{rel_rows}</table>{add_form}</section>
<section id="immich"><h3>Face in Immich</h3>{current}{picker}</section>
<section id="details"><h3>Details</h3><table>{fields}</table></section>
{foot}"#,
        head = HEAD,
        face = face(p, "face"),
        you = if p.is_self { r#" <span class="muted">(you)</span>"# } else { "" },
        fields = field_rows(p, Some(p.id)),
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
