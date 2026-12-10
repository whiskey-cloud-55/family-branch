//! Minimal server-rendered pages. Every value from outside goes through `esc`.

use crate::db::Account;

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

const HEAD: &str = r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Family Branch</title><style>
body{font:16px/1.5 system-ui,sans-serif;max-width:30rem;margin:4rem auto;padding:0 1rem;color:#222;background:#fff}
label{display:block}input,button{font:inherit;padding:.5rem;width:100%;box-sizing:border-box;margin:.25rem 0 .75rem}
button{cursor:pointer}.err{color:#b00020}.muted{color:#666;font-size:.9rem}section{margin-top:2rem}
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

pub fn home(account: &Account, connected: bool, error: Option<&str>) -> String {
    let status = if connected {
        "Connected to Immich with a read-only key named “Family Branch”."
    } else {
        "Not connected to Immich: no key is stored. Sign out and sign in again to reconnect."
    };
    format!(
        r#"{head}<p>Signed in as <strong>{name}</strong> ({email}).</p>
<p>{status}</p>{err}
<form method="post" action="/logout"><button type="submit">Sign out</button></form>
<section>
<h2>Disconnect from Immich</h2>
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
