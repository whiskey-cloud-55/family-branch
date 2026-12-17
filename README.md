# Family Branch for Immich

A family tree and journal built on your Immich photo library.

Contacts come in, get matched to the people Immich recognises from faces, and your tree builds itself from the relationships you add. Stories are written about people, with their photos from Immich. Everything you share goes to the groups you choose.

Self-hosted, open source, plain files. Your family data is markdown you can read and back up.

## What it does

- **Family tree.** Home is your tree, centred on you, with 2 to 4 generations. Click anyone to open their page.
- **People.** Import contacts from a vCard file (you pick who comes in), add people by hand, add parents, partners, children and siblings, and link each person to their face in Immich.
- **Journal.** Write stories about a person on a calendar, with their photos from Immich. Stories are yours alone until you share them.
- **Photos.** Every photo Immich has of a person, by month.
- **Sharing with groups.** Make groups such as "Close family". Each group can see your tree, your contact details and your birthday calendar, and any story you tick for it. Relatives without an Immich account get a private link.
- **Birthday calendars.** Subscribe in Apple Calendar or any calendar app.
- **Privacy.** Mark any detail private, or a whole kind of detail such as birthdays. Private details are never shared.

Works on a phone as well as a desktop.

## How it works

Immich stays the source of truth for photos and faces. Family Branch is a companion service: you sign in with your Immich account, and it creates its own read-only key for you. It has no passwords of its own and only ever acts with your key. Your tree and stories are markdown files in a folder you choose. See [docs/architecture.md](docs/architecture.md).

## Quick start

You need Docker and a running Immich server.

```bash
cp .env.example .env     # set IMMICH_URL
docker compose up --build -d
```

Open http://localhost:8099/login and sign in with your Immich account.

## Configuration

Set these in `.env`:

| Setting | What it does | Default |
| --- | --- | --- |
| `IMMICH_URL` | Your Immich server | `http://host.docker.internal:2283` |
| `FAMILY_BRANCH_DATA` | Folder for trees, accounts and keys. Back it up. | `./data` |
| `FAMILY_BRANCH_BIND` | Address to listen on | `127.0.0.1` |
| `FAMILY_BRANCH_PORT` | Port | `8099` |
| `COOKIE_SECURE` | Set `true` behind HTTPS | `false` |

Family Branch has no login of its own and is meant for a private network such as Tailscale. Don't expose it to the open internet without HTTPS.

Built-in protections: forms sent from another site (including other apps on the same host) are refused; pages can't be framed by other sites; after 5 wrong passwords for one email (50 overall) sign-in pauses for 15 minutes before asking Immich again. `IMMICH_API_KEY` is a development override and is ignored unless `FAMILY_BRANCH_DEV=1`.

## Development

`cargo test`, or without a local Rust toolchain:

```bash
docker run --rm -v "$PWD":/src -v fb-cargo:/usr/local/cargo/registry -w /src rust:1-slim-bookworm cargo test
```

See [CONTRIBUTING.md](CONTRIBUTING.md). Written in Rust (axum, SQLite, reqwest).

## License

MIT. See [LICENSE](LICENSE).
