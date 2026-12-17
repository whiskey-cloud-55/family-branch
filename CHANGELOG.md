# Changelog

## v0.1.0

First release.

### Added
- Sign in with your Immich account. Family Branch makes its own read-only key.
- Import contacts from a vCard file, choosing who comes in.
- People with details, notes and private fields.
- Parents, partners, children and siblings.
- A family tree centred on you, with 2 to 4 generations.
- Links between people and their Immich faces.
- A journal for each person, with photos from Immich.
- Each person's photos, by month.
- Sharing with groups: family tree, contact details, birthday calendar and stories.
- Private links for relatives without an Immich account.
- Birthday calendars you can subscribe to.
- A layout that works on phones.

### Security
- Forms sent from another site are refused.
- Pages can't be framed by other sites, and send content-security and referrer headers.
- After 5 wrong passwords for one email (50 overall), sign-in pauses for 15 minutes.
- `IMMICH_API_KEY` is a development override, ignored unless `FAMILY_BRANCH_DEV=1`.

### Known limitations
- "Today" is calculated in UTC.
- Stories are about one person.
- Duplicate people can't be merged yet.
- Sharing and key handling are still being designed (issue #1).
