# Architecture

Family Branch is a companion service for [Immich](https://immich.app). Immich stays the source of truth for photos, faces and albums. Family Branch adds people, relationships, a family tree, a journal and sharing on top.

## Parts

- **Companion service.** A Rust service (axum, SQLite, reqwest) in `src/`, shipped as a multi-stage Docker image: the runtime image is just the binary, running as a non-root user. It serves server-rendered HTML with very little JavaScript.
- **Family data.** Each account's tree is markdown files in a folder you choose. See [storage.md](storage.md).
- **SQLite.** Accounts, sign-in sessions, private links and calendar feeds only. No family data.
- **Immich.** Read through the signed-in user's own scoped API key. See [immich-api.md](immich-api.md).

Immich has a workflow plugin system, but plugins can't add pages or menus, so Family Branch's web UI is a separate site next to Immich.

## Accounts

- Each user signs in with their Immich account. Family Branch has no passwords of its own.
- Each sign-in checks the email and password with Immich, then logs that Immich session out and discards the password. The first time (or if the stored key stops working) it uses that login to create its own read-only Immich API key. Every request is tied to an Immich user and only ever acts with that user's key.
- Keys are stored in the data folder, separate from the database (so a database export never contains keys), readable only by the service user.
- Each account has its own tree. "Disconnect from Immich" revokes the key, signs out every device, deletes the account's private links and calendar links, and removes the account row, so nothing it shared shows up for anyone. The tree, journal and groups files stay; signing in again reconnects and turns group sharing back on (private links and calendar links have to be made again).

## Pages

- **Home (`/`)** is the family tree, centred on you, with an "Around you" section below it.
- **People** lists everyone; each person has a page with details, relationships, journal, photos and their Immich face.
- **Journal** lives on each person's page as a calendar.
- **Shared** shows stories others have shared with you.
- **Groups** is where you decide what each group can see.
- The account menu has Sign out, Groups, Birthday calendars and Disconnect from Immich.

## Tree layout

`src/tree.rs` works from the signed-in person outwards, so each person gets their closest connection. Generations come from relationships (parents above, children below). Relationship words are gender-free: Parent, Child, Partner, Sibling, Grandparent, Great-grandparent, Grandchild, Great-grandchild, Aunt or uncle, Niece or nephew, Cousin, Parent-in-law, Child-in-law, Sibling-in-law, Step-parent, Stepchild, else Relative. People with no path to you are listed separately. The layout is computed on the server: 168x68 cards, partners side by side joined by a line, children centred under their parents on a bar. A tree shows 2, 3 or 4 generations. An orange badge marks a living person's birthday within 60 days.

## Sharing

Sharing works like circles. You make named groups and share things with groups:

- **Family tree**, **Contact details** and **Birthday calendar** are three switches per group, all off for a new group.
- Each journal entry picks its own groups. Entries are private until you pick one.
- Private fields are never shared, whatever the groups say.
- Members are family with an Immich account on the same server (they sign in and see what's shared under **Shared**) or relatives without one (a private link, read-only, replaceable).

Shared photos are fetched with the sharer's key and only after checking that the photo belongs to something shared with that viewer.

## Birthday calendars

A calendar link is an iCalendar (`.ics`) feed, with `webcal://` for Apple Calendar. Each link belongs to one person in the tree and names every birthday from that person's side ("Avery's birthday (your child)"). It has one yearly all-day event per living person whose birthday isn't private; 29 February falls on 28 February in other years. The link is the key: only its SHA-256 is stored, it's shown once, and a new link turns the old one off. Group members get their own link, a separate secret from their private link. On a Tailscale-only server only calendar apps inside the tailnet can fetch it.

"Today" is UTC for now.
