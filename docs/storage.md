# Storage

Family data is plain markdown with YAML front matter (`src/store.rs`), so you can read and edit it in any editor, version it with git, and sync it like any folder.

It lives in the folder you choose: `FAMILY_BRANCH_DATA` (default `./data`) is mounted into the container at `/data`. It holds the trees, the sign-in database and the Immich keys. Backups and syncing are up to you. It is never in the image or in git.

```text
data/trees/<immich user id>/
  tree.md                                         root: <your person id>; private_kinds: [...]; notes
  groups.md                                       sharing groups and their members
  people/<person guid>/person.md                  one folder per person
  people/<person guid>/journal/<entry guid>.md    one file per story
```

## person.md

Front matter: `name`, `me` (the owner), `immich_person_id`, `source` (contact match key), `parents`, `partners`, `siblings` (person ids), and `details`. Each detail has a `kind`, an optional `label`, a `value`, `private` and `typed`. Everything below the front matter is free notes, kept as written.

- **Ids** are Family Branch's own GUIDs (UUID v4), used as folder names, so no names appear in paths. They are not Immich's ids: not everyone has a face in Immich, and Immich ids change when faces are merged. The Immich id is a field.
- **Relationships:** parents are listed in the child's file (children are found from that). Partners and siblings are written on both people; either side is enough when reading, so a hand edit to one file can't half-break it. Two people can't be parent and child and also partners or siblings.
- **Details:** name parts, nickname, birthday, phone, email, address, organization, title, website, note and related names (Apple's "Mother", "Spouse"), plus Place of birth, Date of death, Place of death, and Other (a field you name yourself). Kinds are listed in `src/people.rs` (`KINDS`).
- **Privacy has two levels:** a single field on one person (`private`), or a whole kind for everyone in the tree (`private_kinds` in `tree.md`). A field is private if either applies. Private fields are hidden from everyone but the owner, in every share, and the check runs last.
- **Typed details** are details you typed in. Re-importing a contact replaces only its imported details and keeps typed ones.

## groups.md

Each group has an id, a name, switches for `tree`, `details` and `calendar`, and members. A member has an id, a name, either an Immich `user` id or none, and `person`: who they are in your tree (used to label their birthday calendar).

## Journal entries

Front matter: `date` (`YYYY-MM-DD`), `title`, `photos` (Immich asset ids, in order) and `shared_with` (group ids; none means only you). The story is the markdown below. A story is about a day that has happened, so dates after today are refused. Entries move with their person if ids are renamed.

## Reads and writes

- **Reads** look at the files fresh on every request, so edits made elsewhere show up at once. Trees of hundreds of people take milliseconds.
- **Writes** go through one lock (read, change, write) and are atomic (temp file then rename). Files are 0600, folders 0700.
- **Hand edits:** a `person.md` that doesn't parse is skipped (and logged) instead of breaking the tree. Values are read as text whatever YAML type they look like, and links to people who don't exist are ignored.

## SQLite

`DB_PATH` holds accounts, sessions, private links and calendar feeds only. Private links and calendar links are stored as a SHA-256 hash, never the link itself.

## Contact import

Contacts come from a vCard (3.0 or 4.0) file you export from your address book. You choose who comes in. A card matches an earlier import by its vCard UID, or by name when it has none (Apple's exports have no UID), and updates that person in place, keeping private marks. Photos and social profiles are skipped and listed in the import summary. People added by hand have no match key, so importing the same contact later adds a separate person.
