# Releasing

Who does what, and what a signature on a release means.

## The key

Releases are signed by hand, by the architect, with a minisign key
that is on no machine that builds or serves (decided 2026-12-10,
question 16). CI builds and writes the list of checksums; it has no
key and cannot sign. A repository that is broken into can therefore
publish files, and cannot make a server install them.

Once:

```sh
sudo apt install minisign
minisign -G -p supersonic.pub -s supersonic.key
```

- `supersonic.key` and its password: off the everyday machine (a USB
  stick), with one backup somewhere else. Never in the repository, a
  CI secret, or a server.
- `supersonic.pub`: its second line (the key itself, one line of
  base64) goes into `RELEASE_KEY` in `deploy/install.sh`. From the
  release that carries it, the installer and each server's daily
  update refuse any release whose `SHA256SUMS` is not signed with it.
- **Until a key is set, releases are checked against their checksums
  only**, which catches a damaged download and nothing else. The
  installer says so when it runs.

Losing the key: servers stop updating by themselves. A new key means a
new `install.sh`, and every operator running it again
(`/etc/supersonic/release.pub` holds the key a server trusts).
A stolen key: the same, urgently; there is no revocation.

## A release

1. On `main`, with CI green: `git tag v0.1.0 && git push origin v0.1.0`.
   A tag with a hyphen (`v0.1.0-alpha.1`) becomes a pre-release, which
   no server updates to by itself.
2. The Release workflow builds the Linux binary in Debian 12, and
   attaches it, the installer files and `SHA256SUMS` to the release.
3. The architect, on his own machine:
   ```sh
   gh release download v0.1.0 -R sebastyijan-fi/supersonic -p SHA256SUMS
   # with the USB stick in:
   minisign -S -s /path/to/supersonic.key -m SHA256SUMS
   gh release upload v0.1.0 -R sebastyijan-fi/supersonic SHA256SUMS.minisig
   ```
4. Check, as a server would:
   `minisign -V -p supersonic.pub -m SHA256SUMS`.

**What the signature says:** "this list of checksums is the release I
tagged." It does not say the binary was built honestly from that tag:
the build is not reproducible yet, so that rests on GitHub's runners.
Building the binary yourself (`deploy/Dockerfile`) and comparing would
say more; today the two will differ in bytes.

Never re-upload a file to a signed release: tag a new one.

## Installing a given release

```sh
curl -fsSL https://github.com/sebastyijan-fi/supersonic/releases/download/TAG/install.sh \
  | sh -s -- --version TAG
```

The script itself comes over TLS from GitHub and is not checked by
anything before it runs: read it first if that matters to you. What it
then downloads is checked.
