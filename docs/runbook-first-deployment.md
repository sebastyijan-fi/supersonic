# Runbook: the first origin

For the person running the server. It takes a fresh Debian 12+ or Ubuntu
24.04+ machine with a public IP address to a running origin, paired with
the artist's own machine and serving one release to a listener somewhere
else. Every step says what to check before the next.

Words: the **server** is the VPS. The **desk** is the artist's own
machine, which holds the signing key. The **listener** is any third
machine.

What the server is and is not trusted with is in
[`spec/origin.md`](spec/origin.md), section 5. In short: it holds the
audio, also before the release date, and no key.

## The short way (operator and app)

Written 2026-12-10, with the operator's area of the app. **Not yet
walked on a real server**: the steps below are what the code does, and
the installer's logic was run only against stand-ins for systemd.

1. On the server, as root, from a checkout or a release's files:
   `./install.sh --binary ./supersonic --public-address SERVER_IP`
   (or, once there is a release: the one line at the top of
   `deploy/install.sh`). It asks what the server is called and where
   notices go (public; may be skipped), and ends by printing a
   **server address** and an **operator code**.
2. In the app: **Run a server**, enter both, **Pair as operator**. The
   code works for one app, for a day, and stops after five wrong tries;
   `supersonic-operator-reset` on the server prints a new one.
3. Still in the app: set the name and contact if you skipped them,
   **Create invite**, and send the link to the artist yourself.
4. The artist, in their app: **Release your own music** (name, twelve
   words on paper), **Your server → Join with an invite**, then
   **Publish a release → Choose a folder**. Their computer needs
   `ffmpeg` with libopus.
5. A listener: paste the server's link (the "link for listeners" on
   the operator's page) into **Library → Paste a link**, **Add this
   server**. The release is on the Front page.

After step 1 nobody needs to log in to the server again. The older,
command-line way follows; it still works.

## 0. Before you start

- [ ] Root access to the server over SSH.
- [ ] The server's public IPv4 address. Below: `SERVER_IP`.
- [ ] One free UDP port. Below, and by default: `47800`.
- [ ] If your provider has a firewall outside the machine (a "cloud
      firewall"), allow **UDP 47800 inbound** there. The installer cannot.
- [ ] The server's clock is right (`timedatectl` says "System clock
      synchronized: yes"). A release starts being served by the server's
      clock.
- [ ] The `supersonic` binary. There are no published releases yet, so
      build it (section 1).

## 1. Build the binary

On any machine with Docker or Podman, from the repository root:

```sh
docker build -f deploy/Dockerfile -t supersonic .
docker create --name tmp supersonic
docker cp tmp:/usr/local/bin/supersonic ./supersonic
docker rm tmp
```

The binary runs on glibc 2.36 and newer. A binary built directly on a
newer system (`cargo build --release -p supersonic-cli`) may not start on
an older server; the installer checks, and says so.

The desk and the listener need the same binary, or one built on them.
The desk also needs `ffmpeg` with libopus, to make the audio files.

## 2. Install on the server

```sh
scp supersonic deploy/install.sh deploy/update.sh deploy/supersonic-*.service \
    deploy/supersonic-update.timer root@SERVER_IP:/root/supersonic-install/
ssh root@SERVER_IP
cd /root/supersonic-install
./install.sh --binary ./supersonic --public-address SERVER_IP
```

What it does: copies the binary to `/usr/local/bin/supersonic`; creates
the system user `supersonic` and `/var/lib/supersonic` (mode 0700);
installs and starts `supersonic-origin.service`; adds a ufw rule for UDP
47800; installs a daily update timer. It does **not** turn a firewall on
that was off, unless you add `--enable-firewall` (which allows SSH first).

Check:

- [ ] `systemctl is-active supersonic-origin` says `active`.
- [ ] `journalctl -u supersonic-origin -n 20 -o cat` shows `origin at:`
      followed by a line ending in `@SERVER_IP:47800`, and a line starting
      `supersonic pair`.
- [ ] `ss -lun | grep 47800` shows the port.
- [ ] `ls -ld /var/lib/supersonic` shows `drwx------ supersonic`.

The daily update does nothing until a release is published on GitHub.
From then on it replaces the binary and restarts the service, and goes
back by itself if the new one does not start. It trusts GitHub over TLS
and a checksum from the same place; releases are not signed.

## 3. An identity on the desk (once)

Skip if the artist has one.

```sh
supersonic --data-dir ~/supersonic keygen --name "Your Name"
```

- [ ] **Write the twelve recovery words down, on paper, in order, now.**
      They are shown once.
      With it and nothing else the identity can be taken back
      (`supersonic recover`); without it, a lost or stolen signing key
      is the end of the identity.
- [ ] Note the artist id.

`~/supersonic` now holds the signing key. Back the directory up like any
key.

## 4. Pair

On the server, get the pairing command (a code lasts 15 minutes, works
once, and five wrong tries void it):

```sh
supersonic-pairing-code
```

It prints `supersonic pair <address> <code>`. On the desk, run exactly
that, with your data directory:

```sh
supersonic --data-dir ~/supersonic pair <address> <code>
```

- [ ] The desk says `paired with the origin` and
      `added to the origins in the artist's profile`.
- [ ] On the server, `journalctl -u supersonic-origin -n 5 -o cat` shows
      `paired for artist <your artist id>`. **If it shows another id,
      somebody else used the code**: stop, and see "Undo" below.
- [ ] On the desk, `supersonic --data-dir ~/supersonic server` says
      `reachable` and that the clock agrees.

If pairing fails with "the origin refused: the code is wrong, used or out
of time", get a new code. If it fails with a timeout, UDP 47800 is not
reaching the server: check the provider's firewall.

## 5. Publish and push

On the desk:

```sh
supersonic --data-dir ~/supersonic publish --title "Title" --artwork cover.png track1.wav track2.wav
supersonic --data-dir ~/supersonic push <manifest hash printed by publish>
```

`push` tells the server to fetch the release **from the desk**, and
waits until the server holds every file. The desk therefore has to be
reachable by the server while it runs. From a machine with a public
address it is. From behind a home router it should be, over the
connection the desk has just opened to the server, but that has not been
tried (see the end of this page); if `push` ends with `failed: the
manifest: ...`, that is what happened. Add
`--release-at <unix seconds>` to `publish` for a release in the future;
the server takes it now and serves it from that moment.

- [ ] `push` ends with `<server> holds the release`.
- [ ] `supersonic --data-dir ~/supersonic server` says the server holds
      1 release, 1 complete.

The desk can now be switched off.

## 6. Listen from somewhere else

On a third machine, on another network:

```sh
supersonic --data-dir ./listener fetch <manifest hash> --from <address> --out ./music
```

with `<address>` as in the pairing command.

- [ ] It ends with `copy state Playable` and writes `.ogg` files that
      play.

That is the whole path: an artist's machine, the artist's server, a
listener, nothing of ours in between.

## Day to day

| To | Do |
|---|---|
| See how the server is, from the desk | `supersonic --data-dir ~/supersonic server` |
| Read the server's log | `journalctl -u supersonic-origin -f` |
| Take a release down | on the desk: `supersonic revoke <release id>`; the server is told at once |
| Replace the signing key | on the desk: `supersonic rotate`; the server is told at once |
| Change the port or address | on the server: `./install.sh --binary /usr/local/bin/supersonic --port N --public-address IP`. The address is in the artist's profile and in the desk's pairing: pair again afterwards. |

## Undo

| What went wrong | What to do |
|---|---|
| A new binary misbehaves | `./install.sh --rollback`: the binary that was there before, and updates off until you turn them on again. |
| The service will not start | `journalctl -u supersonic-origin -n 50 -o cat`. The data is untouched by installing; `--rollback` if a binary was just replaced. |
| The wrong machine paired | Stop the service, delete `/var/lib/supersonic/paired-devices/`, start it, pair again. Unpairing has no command yet. |
| Wipe what the server holds and whom it is paired with, keeping its address | `systemctl stop supersonic-origin`, then in `/var/lib/supersonic` remove `artists`, `blobs`, `copies`, `manifests` and `paired-devices` (keep `node.key`, `node.key.since` and `role`), then `systemctl start supersonic-origin`. The server has the same key and address, holds nothing and is paired with nobody. For clearing a trial before a real identity is paired. (Tried on a local test server on 2026-12-08, not yet on the VPS.) |
| Start over on this server | `./install.sh --uninstall`, then `rm -rf /var/lib/supersonic` and `userdel supersonic`. The server gets a new identity when installed again, so its old address in the artist's profile is dead: pair again and it is replaced. |
| The server is lost or compromised | It held no key. Install a new one and pair; push the releases again from the desk. The audio it held before a release date must be considered out. |
| The desk is lost | Any machine, the recovery key, and `supersonic recover` (it shows what it would endorse first). Then pair that machine with the server. |

## What has been tried

On 2026-12-08, with the server on a 1-CPU, 458 MB Ubuntu 24.04 VPS and a
throwaway identity on a machine on another network, over the internet:
install; pair (code from `supersonic-pairing-code`); push of a released
and a future-dated release; `server` status; a listener fetching the
released one with the desk's node not running (508 KiB, verified, in
0.6 s) and getting only the manifest of the future one; a restart of the
service keeping identity, pairing and releases; a revocation reaching the
server and a new listener being refused; the updater with no release
published; installing again; `--rollback`. The test data was then
deleted.

Not tried: a desk or a listener behind a home router (both machines had
public addresses); two listeners finding each other through the server;
the Docker image on a server (it was run locally); an actual update from
a published release; IPv6.

## Several artists on one server

The server takes up to 64 artists. Each pairs from their own machine as
in step 4: on the server, `supersonic-pairing-code` gives a new code
each time; the artist runs `supersonic pair` with it. An artist's
machine can then push, take down and re-profile that artist's releases
and nobody else's, and sees nothing of the others' uploads
(`docs/spec/origin.md`, "One origin, many artists"). What the artists
share is you, the disk and the uplink: there is no quota per artist yet.

A server that only keeps copies for artists who list it in their
profile, without pairing, is a mirror: run it once with `supersonic
seed --mirror` so that it keeps its key for good.

## What this deployment does not have

- Listeners behind a home router are listed as holders at the address
  the server saw them at, which other listeners often cannot get
  through to; such a holder costs a listener a short wait (0.3 s) before
  the server is used instead. Peer-to-peer between listeners
  across the internet needs relays (`--public-relays` on every node,
  which uses the relay servers of the transport library's makers), and
  that has not been tried yet.
- No TLS and no HTTP: the server speaks QUIC on one UDP port, encrypted
  and authenticated by the nodes' keys.
- No signed releases of the software.
- No backup of the server. Everything on it can be pushed again from the
  desk.
