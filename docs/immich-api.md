# Immich API and plugins

Checked against Immich v3.4.2.

## API used

- `POST /auth/login` returns an `accessToken` and the `userId`.
- `POST /api-keys` takes a `name` and `permissions` (at least one) and returns the `secret` once. A login session can create, update and delete a scoped key. `DELETE /api-keys/{id}`, `GET /api-keys/me` and `POST /auth/validateToken` also exist. Family Branch never asks for the `all` scope.
- Scopes requested: **`person.read`, `face.read`, `asset.read`, `asset.view`, `album.read`**.
  - `person.read` alone covers people and face thumbnails (`/people/{id}/thumbnail`).
  - Photo thumbnails (`/assets/{id}/thumbnail`) need `asset.view` (403 without it).
  - Photo search, `POST /search/metadata` with `takenAfter`/`takenBefore` or `personIds`, works with `asset.read`.
- `GET /users/me` needs `user.read` and isn't used: the login response already returns `userId`.
- Immich searches in UTC. For a day's photos Family Branch fetches a three-day window and filters on `localDateTime`.
- Immich ids are checked to be UUID-shaped before they go into a URL.

Write access was not probed by attempting writes; the key's granted scope list is the evidence that it is read-only.

`dev/check-immich-auth.sh` runs these checks against a throwaway Immich on localhost.

## Plugins

Researched from Immich's `main` source. `GET /plugins` and `GET /workflows` exist on v3.4.2, with `immich-plugin-core` installed.

- **What they are:** WASM via Extism, written in TypeScript with `packages/plugin-sdk`. A `manifest.json` declares `templates` (trigger plus steps) and `methods` (filters and actions). The install method and third-party support weren't found in the source.
- **Triggers:** `AssetCreate`, `AssetMetadataExtraction`, `AssetOcrExtraction`, `AssetTagged`. Person and face triggers (`PersonRecognized`) exist only as commented-out code, so there is no "face recognized" event yet.
- **Outbound calls:** the `httpRequest` host function. The core plugin ships a `webhook` action (POST or PUT JSON, custom header, `allowedHosts`), so Family Branch could receive "new asset" events without a plugin of its own, if the server allows Docker-internal hosts (unverified).
- **Identity:** each event carries a workflow `authToken` used only for a few host functions (albums, tags, http). A plugin gets no general API key, so it can't replace the per-user key Family Branch creates.
- **No UI extensions:** no pages, menus or person-page links, only workflow-builder hints.
