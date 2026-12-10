# Family Branch for Immich

A people-first layer on top of Immich. Contacts come in, get matched to the people Immich recognizes from faces, and a family tree builds itself from those relationships.

(Formerly Mnemosyne / Mnemo / Kinsight.)

## Architecture

- **Immich** is the core engine and source of truth for photos, faces, and albums.
- **Companion service** (own small database) holds people, contact details, and relationships. Reads Immich's people/albums/faces through its API.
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
- **Fallbacks:** SSO-only Immich servers may refuse password login, so the setup page also accepts a pasted key. `IMMICH_API_KEY` (or a Docker secret file) stays as a dev/advanced override.
- **Immich API (v3.4.2 OpenAPI spec, checked 2026-12-08):** `POST /auth/login` returns an `accessToken`; `POST /api-keys` takes `name` + `permissions` (min 1) and returns the `secret` once; `DELETE /api-keys/{id}`, `GET /api-keys/me`, `POST /auth/validateToken` exist. Never use `all`.
- **Live-tested on the dev machine dev Immich v3.4.2 (2026-12-10, `dev/check-immich-auth.sh`):**
  - A login session token **can** create a scoped key (`POST /api-keys` → 201), and can update and delete it.
  - Key scopes: **`person.read`, `face.read`, `asset.read`, `asset.view`, `album.read`.** `person.read` alone covers people and face thumbnails (`/people/{id}/thumbnail`); photo thumbnails (`/assets/{id}/thumbnail`) need `asset.view` (403 without it).
  - `GET /users/me` needs `user.read` (403 without). Not needed: the login response already returns `userId`, and `GET /api-keys/me` works with the key.
  - Write access was not probed by attempting writes; the key's granted list is the evidence.

## Immich plugins (researched 2026-12-10 from `main` source; v3.4.2 dev Immich confirms `GET /plugins` and `GET /workflows` exist, with `immich-plugin-core` installed)

- **What they are:** WASM via Extism, written in TypeScript with `packages/plugin-sdk`; a `manifest.json` declares `templates` (trigger + steps) and `methods` (filters/actions). Install method and third-party support not found in the source.
- **Triggers:** `AssetCreate`, `AssetMetadataExtraction`, `AssetOcrExtraction`, `AssetTagged`. Person/face triggers (`PersonRecognized`) exist only as commented-out code, so **no "face recognized" event yet**.
- **Outbound calls:** host function `httpRequest`; the core plugin ships a `webhook` action (POST/PUT JSON, custom header, `allowedHosts`). So Family Branch can receive "new asset" events from the built-in webhook action without writing a plugin, if the server allows Docker-internal hosts (unverified).
- **Identity:** each event carries a workflow `authToken` used only for a few host functions (albums, tags, http); a plugin gets no general API key, so it can't replace the per-user key Family Branch creates.
- **No UI extensions:** no pages, menus or person-page links, only workflow-builder hints. Family Branch's web UI stays separate, linked from Immich.

## Data model

One record per person: contact fields, relationships, Immich person ID, journal links. Journal entries are dated and link to people.

## Imports

- Contacts export (vCard)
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
