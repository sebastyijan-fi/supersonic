# 0019 — The desktop app is built on a contract, against a mock

- **Status:** accepted (the stack was decided by the architect)
- **Date:** 2026-12-08
- **Milestone:** before M4, in parallel with the M3 report

## Context

The desktop app is a listener node that also seeds, and the artist's
publishing tool. Its UI can be built before the node behind it is
finished, provided it only ever talks to a described boundary. Protocol
changes still to come (ADR 0017, ADR 0018, whatever M3 decides) then do
not reach the UI.

## Decision

**Stack** (the architect's): Tauri 2, React 19 with React Compiler, Vite,
TypeScript. The UI loads from disk, so its size does not matter; React
has the strongest desktop component ecosystem; and the mobile app is
Expo, so state and data logic can be shared. UI components are not
shared: desktop is HTML, hover, keyboard and menus; mobile is native
views and touch.

**The contract** is `docs/spec/desktop-contract.md`. It is not protocol
and may change freely.

What was decided while building it:

- **Rust is the source of truth for the contract.** The types and a
  `Node` trait are in `apps/desktop/backend`; TypeScript types and
  command wrappers are generated with tauri-specta, and a test fails if
  the generated file in the repository is stale. tauri-specta and specta
  are release candidates and are pinned exactly.
- **The contract and the mock are in a crate without Tauri.**
  `apps/desktop/backend` depends on serde and specta only, so the mock
  can be built and tested, and the frontend tests run, without the
  system's webview libraries. `apps/desktop/src-tauri` is the thin shell
  around it.
- **The frontend tests run against the Rust mock, not a second one.** A
  small HTTP bridge serves the mock on 127.0.0.1; the tests put it under
  Tauri's own IPC test hooks, so the generated bindings and the real
  client code are what is exercised. The same bridge lets the UI run in
  a plain browser. A mock rewritten in TypeScript would have been less
  code and would have drifted.
- **The mock's time passes only when told to.** Tests of the publish
  stages and of the origin going away are exact, not timed.
- **The generated bindings live in `packages/client-core`** although they
  import Tauri. client-core takes only types from them, which leaves no
  trace at run time; the desktop app imports the commands. That keeps
  one generated file and no hand-kept copy of the types.
- **Byte counts and times are `u64` in Rust and `number` in TypeScript.**
  Floats would have generated `number | null` everywhere (JSON has no
  NaN); BigInt would have made every sum in the UI awkward. Numbers are
  exact up to 2^53.
- **The recovery-key backup is a gate, not a page.** While an identity
  exists whose backup is not confirmed, the app shows nothing else: no
  menu, and no other screen by address. The node refuses to publish in
  that state too, so the rule does not depend on the UI.
- **TypeScript is held at 6.0** because typescript-eslint does not yet
  support 7.
- **React Compiler through Babel**, the documented stable path. The one
  component using TanStack Virtual is left uncompiled, which the
  compiler does by itself: the virtualizer is an object that changes
  inside.
- **A hash router of thirty lines** instead of a routing library: six
  screens, one parameter.
- **The player shows a command's result at once** and does not wait for
  the node's event, so a click never looks ignored.
- **Radix** for everything with behaviour (sliders, switches, the
  confirmation dialog, progress); native elements for the rest.

## The look, and the words (2026-12-08, the architect's direction)

Music first, technology invisible. The reference is a gig poster or a
zine, not a tech product: paper, ink and one red; heavy type; hard edges
and offset shadows; big covers. Nothing glows, and there are no
dashboards of peers and hashes.

- **Two areas, one app.** "Listen" (library, artists, backed up, out
  soon) is all most people see. "Studio" (publish a release, your
  server, backup words) appears once someone has chosen to be an artist;
  until then there is one quiet link, "Release your own music".
- **Ordinary words.** "Back up this artist", not pin. "Backup words",
  not recovery key. "Your server", not origin. "Out now" and "Out
  15 Jan", not a release timestamp. "From a fan nearby", "From the
  artist's own server", "From this computer" for where music comes
  from. The technical version sits behind a "details" toggle.
- **The mesh shows up in three small places only:** one line under the
  player, one status line, one box in the sidebar.
- **Artists' pages are theirs:** bio, support links, discography.
- **Standard layout:** sidebar, player bar at the bottom.
- **Fonts are bundled** (Archivo Black, Work Sans, Space Mono; all under
  the SIL Open Font License, through `@fontsource`). The app fetches
  nothing from a font service.
- **Light only for now.** The look is paper; a dark version is a design
  question, not a colour swap.
- **Not built: search.** The mockup has a search field. Search over
  artists, releases and scenes needs the release index (M5), and a field
  that finds nothing is worse than none.

## Alternatives

- **Hand-written TypeScript types.** No release-candidate dependency,
  and guaranteed drift.
- **Types generated into the app, with client-core defining its own.**
  Keeps Tauri out of client-core's files entirely, at the cost of two
  sets of types that only structural typing holds together.
- **A workspace of its own for the app.** Would keep the webview
  libraries out of `cargo test --workspace`. Rejected for now: one
  lockfile and one CI are worth more, and the libraries are one
  `apt install`.

## Consequences

- Building the whole workspace on Linux now needs the GTK and WebKit
  development packages (listed in the README and installed in CI).
- The repository has a root `package.json` (npm workspaces) next to the
  root `Cargo.toml`.
- Switching to the real node is implementing `Node` for it and accepting
  `SUPERSONIC_NODE=real`. The trait's `tick` and `take_events` suit a
  mock; the real node will more likely push events, and the trait may
  change then.
- Not done here: audio output (the mock plays nothing), a tray icon,
  auto-start, packaging and updates, translations, and a designed look.
