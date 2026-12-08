# 0023 — Static web origins

- **Status:** proposed (design only; nothing built)
- **Date:** 2026-12-08
- **Milestone:** after M4

## Context

An origin today is a machine running `supersonic origin`. That asks an
artist to keep a server: a few euros a month and somebody to look after
it. Plain file hosting is cheaper and needs nobody: any web host, or
object storage. Cloudflare R2, for one, charges for storage and nothing
for traffic out.

Every chunk of a track is verified against the BLAKE3 root in the signed
manifest. A host that only stores bytes and returns ranges of them
therefore does not have to be trusted with anything but being there.

## Proposal

1. **An `https://` entry in the profile's `origins`.** The field is a
   list of texts already (`identity.md`, section 2); entries that are not
   peer addresses are ignored by nodes today. An entry
   `https://host/base/` is a **static origin**.

2. **Layout under the base URL**, by content address, so that nothing
   needs to be listed and nothing can be swapped unnoticed:

   ```
   <base>/artist                    the chain message (identity.md, section 6)
   <base>/endorsed/<hash>           an endorsement list
   <base>/manifest/<manifest hash>  a signed manifest
   <base>/blob/<blake3 root>        a rendition or artwork, the file as it is
   <base>/obao/<blake3 root>        its outboard: the BLAKE3 tree in 16 KiB groups
   <base>/revoked/<release id>      a signed revocation, if there is one
   ```

3. **Fetching.** The listener gets the outboard once (about 0.4% of the
   file: 64 bytes per 16 KiB), checks it against the root, and from then
   on asks for byte ranges of the blob with HTTP `Range` requests, each
   verified chunk group by chunk group as now. A whole range is one
   request. The size comes from the manifest and is checked against the
   outboard.

4. **Publishing.** `supersonic export-static <dir>` writes the tree;
   the artist uploads it with whatever the host offers (`rclone`, the
   host's own tool). No pairing, no code: the host has no identity.

5. **Listeners still announce to, and look up at, real trackers** if the
   profile also lists a peer address. A profile with only static origins
   has no tracker.

## Trade-offs

- **No tracker.** Holder lookup was the largest lever in M3: 43% of
  bytes from peers without it, 81% with. A release whose only origin is
  static is served by that host alone, apart from whatever a listener's
  neighbours hold. On a host without traffic charges that costs the
  artist nothing; elsewhere it is the whole bill.
- **No release date gate.** A static host serves whatever is on it to
  whoever asks. The manifest's `release_at` binds honest players, not
  the host: files uploaded early can be fetched early by anyone who
  guesses nothing more than the manifest hash. So: upload at release
  time, or wait for encrypted pre-seeding (ADR 0009), which is what
  makes early upload safe.
- **Revocation is only as good as the upload.** A paired origin is told
  of a revocation and answers "none known as of T" from its own clock. A
  static file cannot vouch for a time. A listener treats a static origin
  as a source of bytes and of signed revocations, never as a fresh
  revocation check: freshness has to come from a real origin or, later,
  from signed status statements (ADR 0014). With static origins only, a
  listener's copy stops being served to others after the grace period;
  whether it may still be *played* is a rule that needs deciding here.
- **The host sees every listener's address and what they fetch**, like a
  server origin, and it is a third party's host, not the artist's
  machine. A CDN in front sees the same.
- **The host's terms.** Some hosts and CDNs do not allow serving mostly
  audio or video from their cheap plans. The artist must check; the
  software cannot.
- **A new client dependency**: an HTTPS client in the node (rustls is in
  the tree already through the transport). And a new kind of hostile
  input: HTTP responses. Sizes are known before every request, as now.
- **The service still hosts nothing.** This does not change that product
  decision: the host is the artist's.

## What it would take

Core: nothing (verification is there). Net: an HTTP range source beside
the peer source, with the same limits and the same failure
classification. Node: static origins as sources of last resort after
holders and peer origins; `export-static`. Spec: the layout above and
the revocation rule. A simulator scenario is cheap and worth running
first: static origin without tracker, against the M3 baseline with and
without lookup.

## Questions for the architect

1. May a listener play a release whose only origins are static after the
   grace period has run out, given that nobody can tell it the release is
   not revoked?
2. Should a static origin be allowed as the only origin at all, or only
   beside a peer origin?
