# Contributing

Thanks for helping. Family Branch is a small Rust service; the aim is a family tree and journal that stay plain files on your own server.

## Setup

You need Docker (or a Rust toolchain) and a throwaway Immich to test against. `dev/immich/` has a Docker Compose file for one.

```bash
cd dev/immich && docker compose up -d     # a test Immich: create an admin account
cd ../.. && cp .env.example .env          # set IMMICH_URL
docker compose up --build
```

Open http://localhost:8099/login and sign in with your test Immich account.

## Tests

```bash
cargo test
```

or, without a local toolchain:

```bash
docker run --rm -v "$PWD":/src -v fb-cargo:/usr/local/cargo/registry -w /src rust:1-slim-bookworm cargo test
```

`dev/check-immich-auth.sh` and `dev/e2e-signin.sh` check the sign-in flow against your test Immich. Put test credentials in `dev/test-account.env`, which is gitignored.

## Guidelines

- Never point development or test data at a real photo library.
- Keep family data as plain markdown. No new store for it.
- Private fields stay private everywhere. Add a test for anything that shares data.
- Pages are server-rendered with little JavaScript, and must work on a phone.
- Design notes are in `design/HANDOFF.md`.

## Code map

- `src/auth.rs` sign-in and sessions, `src/immich.rs` Immich API calls, `src/keystore.rs` key files
- `src/store.rs` the markdown file store, `src/people.rs` people and privacy, `src/vcard.rs` contact import
- `src/tree.rs` tree layout, `src/journal.rs` journal, `src/groups.rs` sharing, `src/calendar.rs` birthday calendars
- `src/*_web.rs` request handlers, `src/pages.rs` HTML
