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
- Journal: calendar and day view stack full width; calendar cells shrink, photo grids use 100px tiles (three across on a 375px phone).
- Person and People pages: detail rows stack (label + action on one line, value below); the Immich face picker is a 3-column grid.
- Tap targets: inline buttons and small buttons are 44px tall.
- Checked at 375px with no horizontal overflow: Tree (home), Journal calendar and day view, New entry form, Person, People (import, privacy list, per-person cards), Disconnect, Sign in, and the open account menu. Not checked: the Immich photo picker on a day that has photos, the edit-entry page, and real devices. 

## Home (built 2026-12-11, `home_page` in `src/pages.rs`)

Home is the landing page at `/`, and it is about "me": the person the account has claimed as themselves ("This is me", `people::ensure_self`). The tree lives at `/tree`. Nav is Home / Tree / People / Journal (four equal tabs in the phone bottom bar).

- "Me" card: their face (112px, initials if no Immich face), a "You" chip, name, "Born 1982" style dates, and three buttons: Open my profile, Family tree, New story (pre-filled with today and them).
- Your family: parents, partner, children, siblings in that order, each with how they relate to me and their dates, up to 8, then "N more in the tree". Empty: "No relatives added yet" (Add a relative), or "No one else yet" (Add people) when the tree has only me.
- Recent stories: the 3 newest stories about me, each linking to that day in the journal, then "All your stories". Empty: "No stories about you yet" (Write one).
- Faces to review: a visible Immich face nobody is linked to whose name matches (case-insensitive) a person with no face. Review opens that person's face picker (`/people/{id}#immich`), so nothing links without a click there. Up to 5, then a count of other unlinked faces. Unnamed faces are only counted, because naming happens in Immich.
- Coming up: birthdays of living people in the next 60 days, up to 8, with "turns N" when the birth year is known. Everyone in the tree, not only my family.
- A brand-new tree (no relatives and no stories) also gets a short intro line under the name and the "Three ways in" cards. They disappear once there is something to show.
- Phone: the me card stacks, buttons go full width, the two-column rows become one column.
- Not built: anniversaries (relationships have no dates yet).
- Verified only as a static render of the same markup and CSS at 1280px and 375px with sample data. The Rust was not compiled or tested (no toolchain, Docker blocked): run `cargo test`.

## Empty states (built 2026-12-11, `empty()` in `src/pages.rs`)

One component: a dashed #C9D3CB card on cream with an icon in a tinted circle, a title, one line of help and optional buttons. Two sizes: full (centred, for a whole page or section; buttons stack full width on phones) and `slim` (left-aligned, for inside a card).

- Tree, nobody else yet: "Your tree starts with you", button Add people (`/people#add-people`).
- Tree, people exist but none connected: same title, "You have N people but none are connected yet...", button Choose someone.
- Journal with no entries at all: "Your family journal is empty", orange button Write the first story. Filtered to a person with no entries: "No stories about X yet", button New entry.
- Journal, a day with nothing (others exist): slim "Nothing written for this day". Future days show nothing extra; the header already says so.
- People search with no match: slim "No one matches “q”" with an Add “q” button that creates that person.
- Home: slim "No suggested matches" and "No birthdays in the next 60 days".
- Left as plain muted lines on purpose: person page (no stories, no details, no relationships, face not linked), photo picker with no photos, Immich-unreachable messages.
- Verified as a static render at 1280px and 375px. The Rust was not compiled or tested (no toolchain, Docker blocked): run `cargo test`.

## Add a relative (built 2026-12-11, `add_relative_page` in `src/pages.rs`)

A two-step page at `/people/{id}/relatives/new`, replacing the "X is the [parent] of [Y]" dropdown sentence on the person page, which was easy to get backwards. The relative is always the subject: "Who is Tim's parent?".

- Entry points, all the same page: the person page's Relationships box (button), the tree side panel, an unconnected person's tree card, and "Add a relative" on Home.
- Step 1: four cards (Parent, Partner, Child, Sibling) with a one-line help each, selected one in blue. They are links (`?as=child`), so there is no JavaScript. Two columns on phones. An unknown value shows step 1 again.
- Step 2, "Who is Tim's child?": (a) a search box and a list of people already in the tree who are not yet linked to them in any way, 12 at a time with "N more. Search to narrow the list.", each with a Choose button; (b) "Someone new": a name field (prefilled from the search) that creates the person and links them in one go.
- After adding, it returns to the same step with "Theo is now Tim's child. Add another below, or go back to Tim or see the tree.", because people usually add several in a row.
- Errors show in red on the page: no name, someone not in the tree, or a conflicting link (a parent can't also be a partner).
- The old `/people/{id}/relationships` POST still exists (used by Remove and by tests). Only its form was removed from the page.
- Verified as a static render at 1280px and 375px with sample data. The Rust was not compiled or tested (no toolchain, Docker blocked): run `cargo test`.

## Import contacts (built 2026-12-11, `import_page`, `import_review`, `import_done` in `src/pages.rs`)

The problem it solves: a Contacts export is the whole address book, but a family tree wants only family. So nothing is added until you choose who comes in.

- People page: "Add people" now has an Import contacts button (and "Or add someone by hand"); the old file picker is gone from it.
- Step 1, `/people/import`: how to export a vCard (Contacts on a Mac, iCloud.com, Google Contacts) with the advice to export only family, then a file picker. Button: Review contacts.
- Step 2, review: every contact with a tick box, avatar, name, a New or "Updates existing" chip, and which details it holds (Phone, Email, Birthday, Address). Summary line: "N contacts found: X new, Y already in your tree", plus how many have no name and can't be imported. A short list (40 or fewer) starts ticked; a bigger one starts unticked with "That's a lot of people. Tick the ones who belong in your family." With JavaScript a filter box, Select all / Select none and a live count appear; without it the page still works. The Import button stays at the bottom while scrolling (above the phone tab bar).
- Step 3, done: tiles for added and updated, links to the first 10 people added, what was left out (PHOTO and so on), and three next steps: Match faces (Home), Connect them (tree), Import more.
- Uploads wait in memory for 30 minutes between review and confirm, one per person. A restart or timeout shows "That upload has expired. Choose the file again."
- The old `POST /import` (import everything at once) still exists for tests and scripts.

## Phone nav and My Profile (2026-12-11)

- The phone bottom bar is now three tabs: Home, Tree, Shared (the old Journal tab became Shared on 2026-12-11, see below). People is hidden there.
- On My Profile (your own person page) a top nav with a People pill sits above the name. Other people's pages have no such nav, so on a phone the way back to People is Home, My Profile or search. Desktop still shows People in the header.
- Verified as static renders at 1280px and 375px with sample data. The Rust was not compiled or tested (no toolchain, Docker blocked): run `cargo test`.

## Photos page (built 2026-12-11, `photos_page` in `src/pages.rs`, route `/people/{id}/photos`)

One person's photos from the Immich face they're linked to, newest first, grouped under month headings ("March 2025"). Tiles are square, open the large preview in a new tab, and videos carry a small play badge. "The newest 60 photos." with a Show more button (60 at a time, up to 960) when there may be more; "Write a story" starts a journal entry for that person.

- Entry points: a "See their photos" button in the person page's Face in Immich box (once linked), and a Photos pill next to People in the top nav on My Profile.
- Empty states: not linked ("Link X's face first", Pick their face), not connected to Immich (Sign in), Immich unreachable (slim, Try again), linked but no photos.
- Not built, on purpose: no albums, no tagging or deleting here (Immich owns photos), no photos of several people together.
- Rust not compiled or tested; verified as a static render at 1280px and 375px.

## Not designed yet

Nothing on the original list. Open questions for later: person-page redesign and sharing circles (with the Coding session).

## Journal moved and Shared added (2026-12-11, built by the Coding session; not designed or phone-checked by design)

- The top-bar Journal link is now Shared (`/shared`): stories other people shared with you. Header nav: Home / Tree / People / Shared.
- Each person's journal calendar lives on their own page at `/people/{id}/journal`; `/journal` redirects to your own. Groups (sharing circles) are in `src/groups.rs` and `src/groups_web.rs`.
- Earlier sections above that say "Journal tab" or `/journal` describe the old layout.
- Design review 2026-12-12 (live on the dev machine at 375px, no horizontal overflow on Home, Tree, People, Shared, Groups, My Profile, journal, photos), and fixes made:
  - My Profile top nav is now People, Journal, Photos, so the journal is one tap away on a phone.
  - Shared and Groups empty states use the shared empty-state card (`nothing_shared()`, `no_groups()`), not wrapped in a box (a box gave a double border).
  - Shared has a Manage groups button under its title; Groups is also in the account menu.
- Photos page checked with real data: month heading, five square tiles, avatar from the linked face. Show more and the video badge still unchecked.
- Not yet reviewed: Groups with real members, the private-link box, `/s/{token}`, per-group sharing of tree and contact details (Coding is building it).
