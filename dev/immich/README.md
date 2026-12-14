# Local test Immich (Family Branch)

A throwaway Immich on the dev machine for plugin and API testing, pinned to **v3.4.2**, the same version as production.

- `docker-compose.yml` is the unmodified upstream v3.4.2 release file. Leave it that way so it can be diffed against upstream.
- `.env` sets the version pin and keeps data in `~/immich-dev/`, outside iCloud. The password is for testing only.

## Start

    cd dev/immich
    docker compose up -d

Open http://localhost:2283 and create the admin account. Then upload a few hundred photos of people you know so face recognition has something to cluster.

## Reset to empty

    docker compose down
    rm -rf ~/immich-dev

## Notes

- Port 2283 is published on all interfaces, as upstream does, so other tailnet devices can reach the dev machine on port 2283 while it runs. Stop it when you're not using it.
- When production is upgraded, update `IMMICH_VERSION` here as well.
