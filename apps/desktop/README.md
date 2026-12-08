# Supersonic desktop app

A listener node: it plays music, serves its cache within the user's
limits, backs up pinned artists, and serves the user's own releases. For
artists it is also the publishing tool: releases are encoded and signed
on this machine and pushed to the artist's own server.

For now it runs against a mock node. See `docs/decisions/0019-desktop-app-on-a-contract.md`
and `docs/spec/desktop-contract.md`.

| Folder | What |
|---|---|
| `backend/` | The contract (types and the `Node` trait), the mock node, and a bridge that serves it over HTTP for tests and browsers. No Tauri. |
| `src-tauri/` | The Tauri shell: one command per method of the node, one event. |
| `src/` | The React UI. |
| `test/` | Frontend tests: the whole app against the Rust mock. |

Shared TypeScript (the node interface, state, data fetching, validation)
is in `packages/client-core`.

How to run it is in the repository's README.

## Screens

Taken from the app running against the mock, in a browser through the
bridge: `screenshots/`. The look is described in ADR 0019.

| | |
|---|---|
| Release page | ![Release](screenshots/02-release.png) |
| Library | ![Library](screenshots/01-library.png) |
| An artist's page | ![Artist](screenshots/03-artist.png) |
| Player: "From a fan nearby", with details open | ![Player](screenshots/02b-player-from-a-fan-nearby.png) |
| Studio: publishing | ![Progress](screenshots/04c-publish-progress.png) |
| Studio: your server | ![Server](screenshots/05-your-server.png) |
| Sharing | ![Sharing](screenshots/06-sharing.png) |
| Backup words | ![Backup](screenshots/07b-backup-words.png) |
