# Links

Protocol version 0. Parsing is implemented in `crates/core` (`link`);
the desktop app opens links (`apps/desktop/backend`, `real`). Nothing
an origin serves over HTTPS is built.

There is no central index (ADR 0024). A person gets to music by being
given a link, or by knowing a server.

## 1. Form

A link is an ordinary `https` URL on an origin:

```
origin   https://<host>[:<port>]/s/<origin key>[?udp=<port>]
release  https://<host>[:<port>]/s/<origin key>/<artist id>/<release id>[?udp=<port>]
```

- `<origin key>`: the origin's network key, 64 hex digits.
- `<artist id>`: 64 hex digits. `<release id>`: 32 hex digits. Together
  they name a release whatever version of it is current; a link does
  not name a manifest.
- `<host>`: a DNS name, an IPv4 address, or an IPv6 address in
  brackets.
- `udp`: the UDP port the origin's node listens on, if it is not 47800.
- At most 2048 bytes.

A reader takes hex digits and the scheme and host in either case,
ignores a trailing slash, a fragment, and query parameters it does not
know, and refuses a link with a user name in it. The canonical form,
which software writes, is lower case, without a trailing slash, and
with `udp` only when it is not 47800.

## 2. Why this form

- **It is the address of a page.** An origin with an HTTPS endpoint
  will serve its release page at exactly this URL (roadmap, C14). The
  same link then opens in a browser for somebody without the app, and
  in the app for somebody with it ("open in app" on that page hands
  over the URL as it is).
- **It works before any of that exists.** The key and the host are all
  an app needs to reach the origin's node. An origin without a web
  server, a domain or a certificate has links that work in the app
  today, and keep working unchanged when it gets a page.
- **The key is in the link, so the link says whom to trust.** The app
  connects to the node with that key or to nobody. Whoever answers at
  the host without the key gets nothing: not DNS, not a certificate
  authority, not the web server decides.

## 3. What an app does with a link

The app makes **no HTTPS request** to open a link. It connects to the
origin's node at `<host>`, UDP port `udp`, expecting `<origin key>`.

- **An origin link** shows what that origin lists: its catalogue (ADR
  0024). "Add this server" keeps the subscription, and what it lists
  appears in the library; opening the link alone keeps nothing.
- **A release link** shows that one release: the app looks the release
  up at the origin by artist id and release id, fetches the artist's
  chain and the manifest, and verifies both as always.

What a link cannot do:

- Make anything appear as an artist's that the artist did not sign. The
  origin only says where; the signatures say what.
- Play a release that is revoked, or one before its date.
- Tell the origin anything but that this device asked, for which
  release, and when (under a network key that changes weekly, ADR
  0021).

An origin that lists an artist whose profile does not name it is shown
as "listed by" that origin, not as the artist's home (ADR 0024).

## 4. In the desktop contract

In `apps/desktop/backend` (ADR 0019; commands in
`desktop-contract.md`):

| Method | What it does |
|---|---|
| `open_link(link)` | Reads a link. A release link gives the release's page. An origin link gives the origin and what it lists, without keeping it. Errors: not a link; the server does not answer; nothing there by that name. |
| `add_server(link)` | Subscribes to an origin's catalogue. Its artists and releases appear in the library. |
| `servers()`, `server(id)` | The servers subscribed to, each with its name (host), how many artists and releases it lists, and when it last answered; and one server's page. |
| `remove_server(id)` | Unsubscribes. What this device holds of that server's music stays, like any held release. |

In the app: a field to paste a link into, and "Add this server" on an
origin's page.

## 4a. Invite links

`<a server's link>#invite=<64 hexadecimal digits>`: an invite to
publish on that server (`origin.md`, section 7.4). Read as an ordinary
link it is the server's link; the fragment is dropped. The token is a
secret until used: an app does not log it, does not show it in a list,
and sends it only to the server the link names, only when the person
chooses to join.

## 5. Open

- A release is looked up in the origin's catalogue (`feeds.md`), which
  the app fetches whole. Fine for an origin of one artist or thirty; a
  lookup of one release is to be added before origins grow large.
- The app asks DNS for `<host>`. A resolver therefore learns which
  origin's host a device looks up, as with any address.
- A `supersonic:` scheme for operating systems that hand links to
  apps: not needed while the link is `https`, and a page can offer
  "open in app" by whatever each platform provides. Left for the
  platform work.
