# Threat model

Status: M2. This section states what a Supersonic implementation may trust.
The other sections follow from it.

## The principle

**Anyone can generate an artist key.** A valid signature proves which key
made a statement. It proves nothing about the intent of whoever holds the
key. Therefore:

- Every manifest, revocation, blob and peer is **untrusted input**, signed
  or not.
- "Validly signed" means *authentic*, never *safe*. No size, count, length,
  offset, time or hash that comes out of a manifest may be used to allocate
  memory, reserve disk, request data or decide what to serve until it has
  been checked against a limit this specification states.

## What an attacker is assumed able to do

- Create any number of artist keys and sign any manifests and revocations
  with them, including manifests that refer to blobs the attacker does not
  have or that belong to someone else's release.
- Run any number of peers that speak the protocol correctly, incorrectly, or
  slowly, and that answer or stay silent as they choose.
- Read everything that is public: published and scheduled manifests, and so
  the hashes of audio that has not been released yet.
- Offer any bytes to a peer that asks for a blob.

The attacker cannot forge a signature for a key they do not hold, find a
second blob for a BLAKE3 hash, or make an honest peer's clock run correctly.

## Rules that follow

1. **Limits before use.** A manifest outside the limits in
   [`manifest.md`](manifest.md) is invalid. The limits are checked when a
   manifest is decoded, before its signature gives it any standing.
2. **Bounded decoding.** Decoding untrusted bytes MUST use memory in
   proportion to the bytes actually present, not to lengths they declare.
3. **Bounded transfers.** A peer knows how large a blob may be before it
   asks for it (the manifest states every size; a manifest itself is at most
   1 MiB) and MUST stop a transfer that would exceed it. A peer MUST bound
   how long it waits to connect and how long a transfer may stall.
4. **Content is verified, not believed.** See [`transfer.md`](transfer.md).
5. **Serving is decided per release.** That a blob is named by some validly
   signed manifest is not a reason to serve it. A peer serves a blob only in
   a role (manifest, artwork, audio) that a release it knows gives it, and
   only if that release allows it now. Audio of a release that is not yet
   out, or that is revoked, MUST NOT be served under any other role that
   another manifest assigns to the same hash.
6. **Silence is not evidence.** Not having heard of a revocation is not a
   revocation check. Only an exchange with another party counts, and a
   check whose age cannot be established is stale.
7. **Arithmetic is checked.** Implementations run on 32-bit devices. Sizes
   and indexes are 64-bit on the wire and MUST NOT be truncated.

## Not yet addressed

- A peer cannot yet tell a revocation it has not received from one that does
  not exist; ADR 0014 proposes a signed status statement.
- Peers that waste resources within the limits (many small valid releases,
  many connections) are not yet rate-limited.
- A peer that misbehaves is rejected for one fetch only; reputation arrives
  with the mesh. Keys are free, so rejecting a key does not keep an
  attacker away; the defence has to be in which peers are chosen.
- **Eclipse of the gossip overlay.** Peer keys are free. An attacker can
  try to fill a victim's view of random neighbours with its own nodes and
  then withhold revocations from it. The freshness rule bounds the harm
  (a node that hears nothing from an authority stops serving after the
  grace period), but the victim would keep playing and holding what it
  should have dropped. To evaluate in M4: a limit on view slots per
  network prefix, a preference for long-lived neighbours, and the signed
  server checkpoints as a channel the overlay cannot block.
- **Artist profiles (ADR 0017, not yet implemented).** A stolen signing
  key can publish and revoke until the artist rotates it with the
  recovery key; what it signed then stops counting unless endorsed. A
  peer can withhold a newer profile; freshness statements and checkpoints
  commit to the latest profile version so that this is noticed. A stolen
  or lost recovery key ends the identity. A profile and an endorsement
  list are untrusted input with hard limits, like a manifest.
- **Accounts are free.** At launch a device's identity is tied to a free
  account (an email address or phone number, rate-limited), not to a
  paid one. Making many identities is therefore cheap, and every defence
  that counts identities (eclipse resistance, peer selection, any
  reputation) has to assume so.
