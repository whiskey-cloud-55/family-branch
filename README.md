# Family Branch for Immich

A people-first layer on top of Immich. Contacts come in, get matched to the people Immich recognizes from faces, and a family tree builds itself from those relationships.

(Formerly Mnemosyne / Mnemo / Kinsight.)

## Architecture

- **Immich** is the core engine and source of truth for photos, faces, and albums.
- **Companion service** keeps each account's family tree as **markdown files** (people, details, relationships; journal next) and a small SQLite database for accounts and sign-in sessions only. Reads Immich's people/albums/faces through its API.
- **Immich workflow plugin** (filters/actions) feeds the companion events such as new photos. Immich plugins are workflow-only: no custom pages, and third-party install is manual.
- **Web UI** (small) shows the tree, linked from Immich.

## Accounts, keys and sharing (decided 2026-12-08)

Built for other people to run, so no secret is hand-edited into an `.env`.

- **One connection per Immich account.** Each user signs in to Family Branch with their Immich account. On first sign-in Family Branch uses that login once to create its own scoped, read-only API key in Immich (named "Family Branch": people, faces, assets, albums), then discards the password and session. The key is listed in the user's Immich settings, where revoking it disconnects Family Branch.
- **Sign-in is Immich's.** Family Branch has no passwords of its own; every web request is tied to an Immich user, and it only ever acts with that user's key.
- **Key storage:** in the data volume, separate from the main database (so a DB export never contains keys), readable only by the service user. No encryption at rest: the decryption key would sit on the same disk, so it would only look secure.
- **Sharing (decided 2026-12-08: both kinds):**
  - *With other Immich users on the same server* (built first): the viewer signs in with their own Immich account and gets read-only access to the owner's tree. Their key can't see the owner's library, so Family Branch serves face thumbnails with the owner's key, strictly limited to people in the shared tree, never arbitrary assets.
  - *By link, for relatives without an Immich account* (built second): an unguessable link, read-only, with expiry and one-click revoke. The link acts as a password, so it shows only the shared tree and its face thumbnails, and every link is listed for the owner.
  - *What a share includes* (decided 2026-12-08): each share is set to one of three modes: **share everything**, **share nothing** (off, without deleting the share), or **select what to share**. Applies to both kinds of share. "Select" picks on two axes (decided 2026-12-08): **which people or branches** (e.g. one side of the family, or hiding specific people) and **which kinds of information** about them (names, relationships, faces, contact details, journal entries). Default (decided 2026-12-08): a new share starts as "select" with names, relationships and faces on, contact details and journal off.
  - *Private fields* (decided 2026-12-08): the owner can mark a field (e.g. Birthday) private. A private field is never shown to anyone but the owner, in every share and every mode, including "share everything". It is checked last, so no share setting can override it. Two levels, both supported: a field can be private **for everyone** (e.g. every Birthday) or **for one person** (e.g. only Grandma's address). A field is hidden if it is private at either level.
- **Groups (decided 2026-12-11, replaces the per-share modes above; journal sharing built 2026-12-11):** sharing works like Google+ circles. You make named groups ("Close family", "Cousins") and share things with groups.
  - *Members:* both kinds above. Family with an Immich account on the same server sign in and see what's shared with them under **Shared** (`/shared`); they can be added once they've signed in to Family Branch (Immich's user list needs `user.read`, which the key doesn't have). Family without one get a private link **per member** (`/s/<token>`, not per group, so one relative can be cut off alone): shown once, replaceable, only its SHA-256 stored (`share_link` table), dead when they're removed from the group, the group is deleted, or the owner disconnects.
  - *Built (2026-12-11):* `/groups` (make, rename, delete groups; add an account or a relative; new link; remove), a "Who can see this" tick list on each journal entry, `/shared` and `/s/<token>`. Photos in shared stories are fetched with the sharer's key, and only for photos in a story shared with that viewer. Tree and contact details per group built 2026-12-12 (below).
  - *What's shared:* each thing picks its groups: the tree (names, relationships, faces), contact details, and each journal entry on its own. Private fields stay private to the owner whatever the groups say (checked first, before any group switch).
  - *Tree and contact details (decided and built 2026-12-12):* each group has two switches on `/groups`, **Family tree** and **Contact details**, both off for a new group. The tree means **everyone** in it (no per-branch or per-person selection: decided 2026-12-12, "everything except the private fields"); contact details are a separate switch. A viewer in several groups gets the union. Details without the tree shows names and details only (no relationships, no faces). Read-only pages: `/shared/<owner>/tree|people|people/<id>` for signed-in members, `/s/<token>/tree|people|people/<id>` for link members (no-store, no-referrer). Faces are served at `…/faces/<person guid>` with the sharer's key, only for people in a tree shared with that viewer, so visitors never see Immich ids.
  - *Journal entries default to only you* until you pick groups for them.
  - *Journal lives on the person pages* (decided 2026-12-11): a Journal tab on each person with their calendar and stories; the top-bar Journal page goes away.
  - *Birthday calendar (decided and built 2026-12-14):* a third switch per group, **Birthday calendar**. With it on, the owner can say who each member is in their tree ("In your tree"), and the member's calendar names everyone from that person's side ("Tim's birthday (your parent)"); unplaced members get plain names. Members make their own subscribe link at `/shared/<owner>/calendar` or `/s/<token>/calendar` (shown once, replaceable). It is a separate secret from the private link (`group_feed` table, SHA-256 only, `viewer` = `u:<user>` or `m:<member>`), so handing it to a calendar host never gives away the tree pages. The feed `/birthdays/<token>.ics` checks access on every fetch: it stops when the switch goes off, the member is removed, or the owner disconnects. Only names and birthdays of living people; private birthdays are left out.
- **Fallbacks:** SSO-only Immich servers may refuse password login, so the setup page also accepts a pasted key. `IMMICH_API_KEY` (or a Docker secret file) stays as a dev/advanced override.
- **Immich API (v3.4.2 OpenAPI spec, checked 2026-12-08):** `POST /auth/login` returns an `accessToken`; `POST /api-keys` takes `name` + `permissions` (min 1) and returns the `secret` once; `DELETE /api-keys/{id}`, `GET /api-keys/me`, `POST /auth/validateToken` exist. Never use `all`.
- **Live-tested on the dev machine dev Immich v3.4.2 (2026-12-10, `dev/check-immich-auth.sh`):**
  - A login session token **can** create a scoped key (`POST /api-keys` → 201), and can update and delete it.
  - Key scopes: **`person.read`, `face.read`, `asset.read`, `asset.view`, `album.read`.** `person.read` alone covers people and face thumbnails (`/people/{id}/thumbnail`); photo thumbnails (`/assets/{id}/thumbnail`) need `asset.view` (403 without it). Photo search `POST /search/metadata` (`takenAfter`/`takenBefore`, `personIds`) works with `asset.read` (checked 2026-12-11 on v3.4.2); `/assets/statistics` and `/server/about` need scopes we don't ask for.
  - `GET /users/me` needs `user.read` (403 without). Not needed: the login response already returns `userId`, and `GET /api-keys/me` works with the key.
  - Write access was not probed by attempting writes; the key's granted list is the evidence.

## Immich plugins (researched 2026-12-10 from `main` source; v3.4.2 dev Immich confirms `GET /plugins` and `GET /workflows` exist, with `immich-plugin-core` installed)

- **What they are:** WASM via Extism, written in TypeScript with `packages/plugin-sdk`; a `manifest.json` declares `templates` (trigger + steps) and `methods` (filters/actions). Install method and third-party support not found in the source.
- **Triggers:** `AssetCreate`, `AssetMetadataExtraction`, `AssetOcrExtraction`, `AssetTagged`. Person/face triggers (`PersonRecognized`) exist only as commented-out code, so **no "face recognized" event yet**.
- **Outbound calls:** host function `httpRequest`; the core plugin ships a `webhook` action (POST/PUT JSON, custom header, `allowedHosts`). So Family Branch can receive "new asset" events from the built-in webhook action without writing a plugin, if the server allows Docker-internal hosts (unverified).
- **Identity:** each event carries a workflow `authToken` used only for a few host functions (albums, tags, http); a plugin gets no general API key, so it can't replace the per-user key Family Branch creates.
- **No UI extensions:** no pages, menus or person-page links, only workflow-builder hints. Family Branch's web UI stays separate, linked from Immich.

## Storage (decided 2026-12-10)

Family data is plain markdown with YAML front matter (`src/store.rs`), so it can be read and edited in any editor (Obsidian), versioned with git and synced like any folder.

**Where it lives is the person running it's choice:** `FAMILY_BRANCH_DATA` in `.env` (default `./data` beside the compose file) is a folder on the host mounted into the container at `/data`. It holds the trees, the sign-in database and the Immich keys; backups and syncing are up to them. It is never in the image or in git.

```text
data/trees/<immich user id>/          (TREES_DIR, default: trees/ beside the database)
  tree.md                             root: <your person id>; private_kinds: [...]; notes below
  groups.md                           sharing groups: id, name, tree/details/calendar switches, members (id, name, user: <immich user id> or none, person: who they are in the tree)
  people/<person guid>/person.md      one folder per person
  people/<person guid>/journal/<entry guid>.md   one file per story; shared_with: [group ids] (none = only you)
```

`person.md` front matter: `name`, `me` (the owner), `immich_person_id`, `source` (contact match key), `parents`, `partners`, `siblings` (person ids), and `details` (each `kind`, optional `label`, `value`, `private`, `typed`). Everything below the front matter is free notes, kept as written.

- **Person ids are Family Branch's own GUIDs** (UUID v4), and are the folder names: no names anywhere in paths. Trees from before this rule (name-based ids like `avery-example-7f3a`) are renamed to GUIDs at start, links included. Not Immich's ids: not everyone has a face in Immich, and Immich ids change when faces are merged. The Immich id is a field.
- **Relationships:** parents are listed in the child's file (children are found from that). Partners and siblings are written on both people; either side is enough when reading, so a hand edit to one file can't half-break it.
- **Journal (2026-12-11):** a `journal/` folder inside each person's folder (Tim's choice: stories belong to the person they're about), one file per entry. Front matter `date` (`YYYY-MM-DD`), `title`, `photos` (Immich asset ids, in order); the story is the markdown below. Entries move with their person if ids are renamed. A file with no valid date is skipped (and logged). Tagging other people in an entry isn't built yet.
- **Reads** look at the files fresh on every request, so edits made elsewhere show up at once. Family-sized trees (hundreds of people) are milliseconds; a cache can come later if needed. **Writes** go through one lock (read, change, write) and are atomic (temp file + rename); files are 0600, folders 0700.
- **Hand edits:** a `person.md` that doesn't parse is skipped (and logged) instead of breaking the tree; values are read as text whatever YAML type they look like; links to people who don't exist are ignored.
- **SQLite** (`DB_PATH`) now holds only accounts and sessions. On first start after this change, people in the old tables (schema v1-v3) were copied into markdown and the tables dropped (schema v4); the database as it was is kept as `<db>.before-markdown`.

## Data model

History: schema v1-v3 below described the SQLite tables people lived in until the markdown move (2026-12-10). The rules (privacy, relationships, re-import) carry over unchanged to the files.

Schema v1 (2026-12-10, `src/db.rs`; version in `PRAGMA user_version`):

- **Every person belongs to one Immich account** (`person.owner_user_id`), so each account has its own tree. Deleting an account removes its people.
- **One row per value** in `person_field` (`kind`, `label`, `value`): name parts, nickname, birthday, each phone/email/address, org, title, website, note, and related names (Apple's "Mother", "Spouse"...). Kinds and their sharing category are listed in `src/people.rs` (`KINDS`).
- **Privacy, two levels:** `person_field.private` (this field on this person) and `private_kind` (this kind for everyone in the owner's tree). A field is private if either is set. Sharing (step 5) must hide private fields last, after every share setting.
- **Sharing categories:** names; relationships (related names); contact details (birthday, phone, email, address, org, title, website, note). Faces and journal are added with their features. *Birthday is filed under contact details, so it's hidden by the default share settings.*
- **Re-import** matches by vCard UID, or by name when the card has none (Apple's exports have no UID), and updates in place, keeping per-field private marks on unchanged values.
- **Schema v2 (2026-12-10):** `person.is_self` marks the account owner's own person, the root of their tree (created on first visit, at most one per owner). Relationships: `parent` (person_a is a parent of person_b), `partner`, `sibling` (stored once, person_a < person_b); unique per pair and kind. Two people can't be parent/child and also partners or siblings, or each other's parent.
- **Immich link:** `person.immich_person_id`, at most one person per face per owner. Picked on the person page from the user's own (non-hidden) Immich people, with name matches suggested. Thumbnails are proxied through `/immich/people/{id}/thumbnail` with the user's key; ids are checked to be UUID-shaped before they go into an Immich URL.
- **Tree (`src/tree.rs`):** breadth-first from the owner, so each person gets their closest connection; generations from relationships (parents above, children below); gender-neutral labels (Parent, Child, Partner, Sibling, Grandparent, Aunt or uncle, Niece or nephew, Cousin, Parent-in-law, Child-in-law, Sibling-in-law, Step-parent, Stepchild, else Relative). People with no path to the owner are listed separately. First pass: rows by generation, no connecting lines yet.
- **Schema v3 (2026-12-10):** `person_field.manual` marks details typed in by the user. Re-importing a contact replaces only its imported details; typed-in ones are kept and can be removed (imported ones can't: they come from the card). People can also be added by hand (no `source_key`, so a later import of the same contact adds a separate person until merging exists).
- **Design (2026-12-10):** follows `design/HANDOFF.md` (colors, nav, tree cards and lines, side panel), with these decisions that differ from the design: (superseded 2026-12-14: Home at `/` **is** the family tree, rooted at the signed-in person, with "Around you" below it: closest family, recent stories, faces to review, birthdays coming up; `/tree` redirects to `/` keeping `?p=`/`?g=`; nav is Home / People / Shared, phone bar Home / Shared. Decided 2026-12-14: no side panel; each card opens that person's page, `?p=` centres the tree on someone else (labels from their side) and person pages have a "Show in tree" button; shared trees show plain cards); relationship words stay gender-free (Parent, Child, Partner, Sibling); the account menu drops down from the avatar; private-field controls live on People and person pages. Journal, Faces to review and Coming up aren't in the nav until they're built.
- **Tree drawing (`tree::layout`):** server-side positions, 168x68 cards, partners side by side joined by a line, children centred under their parents on a bar. 2/3/4 generations pick rows around you (children first, then parents, then grandparents). Cards show birth/death years from the Birthday and Date of death details; an orange badge marks a living person's birthday within 60 days.
- **Field kinds:** besides the vCard ones, Place of birth, Date of death, Place of death, and Other (a field you name yourself; its label is the name).
- **Journal pages (2026-12-11):** `/journal` is a month calendar (Sunday first) with a day pane: pick a day to read its entries or write a new one. Days with entries show a count and their first photo. "Whose stories" filters to one person. The entry form offers photos from Immich taken that day (local time: Immich's search is UTC, so a three-day window is fetched and filtered by `localDateTime`), plus, if the person is linked to a face, the newest photos of them. Photos are served through `/immich/assets/{id}/thumbnail` with the user's own key, so only their own library shows. Each person page lists their stories. *Design differs:* `Journal.dc.html` has an entry list on the left; this has the calendar there instead.
- **No future days (2026-12-11):** stories are about days that have happened. The form's day can't be after today (checked on the server too), and later days are greyed out on the calendar.
- **"This is me" (2026-12-11):** every person page except your own has a button to make that person you: the tree's root, what the tree page centres on (it scrolls to your card) and the default for new stories. The empty "you" made at first sign-in is removed when you claim someone else (only if it has nothing in it: no details, face, notes, relationships or stories); anyone else you were before stays as an ordinary person.
- **Birthday calendars (2026-12-11, `src/calendar.rs`, `src/calendar_web.rs`):** `/calendar` (account menu → Birthday calendars) makes secret subscription links (iCalendar `.ics`, `webcal://` for Apple Calendar). Each link belongs to one person in the tree, and every birthday is named from that person's side: "Avery's birthday (your child)", "Your birthday". One yearly all-day event per living person (no date of death) whose birthday isn't private; 29 February falls on 28 February in other years. The feed has no session, so the link is the key: only its SHA-256 is stored (`calendar_feed` table), it's shown once, making a new link for that person turns the old one off, and Disconnect turns all of them off. On a Tailscale-only server only calendar apps inside the tailnet can fetch it (not Google Calendar or iCloud-hosted subscriptions).
- **"Today"** is UTC for now (the calendar's today marker and the default day); a `TZ` setting can come later.
- **Pages:** a top bar on every page with Tree, People, Journal and a person icon (your linked Immich face, if any) opening the account menu: who you are, connection status, Sign out, and Disconnect from Immich (its own page, since it needs the password).

## Imports

- Contacts export (vCard 3.0/4.0; Apple Contacts: File → Export → Export vCard), uploaded on the People page. Photos and social profiles are skipped and listed in the import summary; faces will come from Immich. Quoted-printable (vCard 2.1) values are skipped. Real exports stay in gitignored `data/imports/`; tests use made-up cards.
- Apple Notes Markdown export (journal material)

## Host

production (Mac, Docker, Tailscale-only). Prefer self-hosted, open source, plain files.

## First steps

1. Check Immich's current plugin SDK and API for people/faces
2. vCard import into the people store
3. Auto-build a first-pass tree from relationships

## Environments

- **dev machine = dev.** All building and testing happens here, against the throwaway Immich in `dev/immich/` (http://localhost:2283, pinned to production's version). `.env.example` defaults to it.
- **production = production.** Real photo library. Nothing points at production until a version has been verified on dev machine. Never aim dev builds, test imports or API experiments at production's Immich or its API key.

## Running the companion service (dev, on dev machine)

Written in Rust (axum, SQLite, reqwest). Multi-stage Docker build, so the runtime image is just the binary.

    cd dev/immich && docker compose up -d     # test Immich, create admin, make an API key
    cd ../.. && cp .env.example .env          # set IMMICH_API_KEY from the dev Immich
    docker compose up --build
    curl localhost:8099/health
    curl localhost:8099/immich/ping

Local dev: `cargo test`, then `DB_PATH=./data/family-branch.db BIND_ADDR=127.0.0.1:8000 cargo run`.

## Deploying to production (production)

Only after it works on dev machine. Use a separate `.env` on production with production's `IMMICH_URL` and its own API key, and set `FAMILY_BRANCH_BIND` to production's tailnet IP.
