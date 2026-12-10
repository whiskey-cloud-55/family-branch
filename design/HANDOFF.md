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

## Not designed yet

Photos page, contacts import flow, add-relative flow, empty states, phone layout.
