# Family Branch: website design handoff


The page markup is saved next to this file as `Main.dc.html`, `Tree.dc.html`, `Person.dc.html`, `Journal.dc.html` and `Nav.dc.html`. They are plain HTML with inline styles. Read them for exact sizes, spacing and colors. Ignore the `<x-dc>`, `{{ }}` and `dc-import` wrappers: they are the design tool's format, not part of the app.

All names, dates and journal text in the design are sample data. Contact fields show as [PHONE NUMBER], [EMAIL ADDRESS], [HOME ADDRESS]. Photos are tinted placeholder tiles.

## Look

Colors
- Page background: #FAF9F5 (cream). Cards: #FFFFFF with 1px #DDE4DD border, radius 16 (hero cards 20).
- Text: #1F2A24. Muted text: #4A5750.
- Greens (brand): deep #1F5C42 (primary buttons, active nav text), #2F7D5B (logo tile), #4F8F70, leaf tint #CFE6DA, pale #E1EEE6 (active nav, chips).
- Blue (Immich things, faces to review, selected person): #2F6FB0 outline, text #1F4F85, tint #DCE9F7.
- Orange (dates, birthdays, "New entry"): #E07A2F fill, text on tint #8A3E0C, tint #FBE3D2.
- Tree lines: #B9C8BE, 2px.

Type: system-ui stack. h1 36 to 56 weight 600, h2 22 to 32 weight 600, body 15 to 19, small 12 to 14. Two weights in practice: 500 and 600.

Shape: buttons min-height 48, radius 12 (outline buttons 1.5px #2F6FB0). Chips radius 14 to 16. Avatars are circles with initials until real Immich thumbnails are wired in.

Logo: green tile with a cream leaf, two branches feeding into a dark green "ch". Wordmark: "Family" small above "Bran", "Immi" below in a lighter green, both joining "ch" on a pale leaf.

## Pages and what they need

1. Home (`Main`): hero with CTA to the tree and a contact import button; three entry cards (tree, people and photos, journal); "Faces to review" (Immich faces with suggested contact matches); "Coming up" (birthdays and anniversaries for the next 60 days).
2. Family tree (`Tree`): 3 generations, couples joined by a line, children hung from a bus line under the couple. Cards 168x68 with avatar, name, birth/death. Selected person has a 2px blue border. Side panel: parents, partner, children chips, Open profile, Add a relative. Generation toggle (2/3/4). Birthday badge on a card when within the window.
3. Person profile (`Person`): header (avatar, name, relationship chips, anniversary chip), tabs (Overview, Photos, Journal, Contact), photo grid pulled from the linked Immich person, journal mentions, contact card with import-from-contacts, family list, Immich match card with Change match.
4. Journal (`Journal`): entry list on the left, reading pane on the right with tagged people chips, text, photos from Immich, Tag people, Add photos from Immich, New entry.
5. Nav (`Nav`): logo, Home / Tree / People / Journal, search people, user avatar. Active link has a pale green pill.

## Data each screen implies

- Person: id, name, birth, death, relationships (parents, partners, children), contact fields, Immich person id, journal links.
- Journal entry: date, title, body, tagged person ids, photo asset ids from Immich.
- Faces to review: Immich unnamed or unlinked people, plus suggested contact matches.
- Upcoming: derived from birth dates and partnership dates.

## Phone layout (built 2026-12-11, `src/pages.rs`, one `@media (max-width:720px)` block)

- Top bar: logo + account avatar on one row, full-width search below. Not sticky.
- Nav moves to a fixed bottom tab bar (Tree / People / Journal), 3 equal columns, safe-area aware. Active tab keeps the pale green pill. Body gets bottom padding to clear it.
- Page padding 16, h1 28, cards radius 14 with 16 padding. Inputs stay 16px+ so iOS doesn't zoom on focus.
- Tree: the generation toggle fills the width; the tree canvas scrolls sideways inside its card; the side panel drops below at full width.
- Journal: calendar and day view stack full width; calendar cells shrink, photo grids use 110px tiles.
- Person and People pages: detail rows stack (label + action on one line, value below); the Immich face picker is a 3-column grid.
- Tap targets: inline buttons and small buttons are 44px tall.
- Checked at 375px with no horizontal overflow: Tree (home), Journal calendar and day view, New entry form, Person, People (import, privacy list, per-person cards), Disconnect, Sign in, and the open account menu. Not checked: the Immich photo picker on a day that has photos, the edit-entry page, and real devices. 

## Home (built 2026-12-11, `home_page` in `src/pages.rs`)

- `/` is now Home; the family tree moved to `/tree`. Nav is Home / Tree / People / Journal (four equal tabs in the phone bottom bar).
- Follows `Main.dc.html`: hero with the tree CTA and "Import contacts" (goes to `/people#add-people`), "Three ways in" cards, "Faces to review", "Coming up". The hero preview is a decorative SVG with no letters and no sample names. On phones the preview is hidden and the CTAs stack full width.
- Faces to review: a visible Immich face nobody is linked to whose name matches (case-insensitive) a person with no face. The button, Review, opens that person's face picker (`/people/{id}#immich`), so nothing links without a click there. Shows up to 5, then a count of other unlinked faces. Unnamed faces are only counted, because naming happens in Immich, not here.
- Coming up: birthdays of living people in the next 60 days, up to 8, with "turns N" when the birth year is known.
- Not built: anniversaries (relationships have no dates yet), so "Coming up" is birthdays only.
- Verified only as a static render of the real markup and CSS at 1280px and 375px with sample data. The Rust was not compiled or tested in this session (no toolchain, Docker blocked): run `cargo test` before deploying.

## Not designed yet

Photos page, contacts import flow, add-relative flow, empty states.
