# Contributing

Thanks for wanting to help. A few rules keep the project healthy.

## Sign your commits (DCO)

Every commit must carry a `Signed-off-by` line with a name you are known by
(a legal name or an established pseudonym) and an email address you can be
reached at:

```
Signed-off-by: Jane Example <jane@example.org>
```

Add it with `git commit -s`. By signing off you certify the Developer
Certificate of Origin, reproduced below: in short, that you wrote the change
or otherwise have the right to submit it under the license of the files you
touched. There is no contributor license agreement, and you keep the
copyright in your contribution.

CI rejects pull requests that contain unsigned commits. To fix a branch:

```sh
git rebase --signoff main
```

## Licenses

Your contribution is licensed under the license of the part you change (see
the License section of the README):

- `crates/core`, `crates/net`, `crates/node`, `crates/ffi`: MIT OR Apache-2.0
- `crates/server`, `crates/sim`, `crates/ingest`, `apps/*`: AGPL-3.0-only
- `docs/`: CC BY 4.0

## Working rules

- Small, reviewable commits. Each commit leaves `cargo fmt`, `cargo clippy`
  and `cargo test` passing.
- A change to protocol behaviour updates `docs/spec` in the same commit.
- A non-obvious decision gets a short ADR in `docs/decisions`.
- `crates/core` does no I/O and never reads the clock.
- No secrets in the repository. Test keys only, clearly marked.

## Developer Certificate of Origin

```
Developer Certificate of Origin
Version 1.1

Copyright (C) 2004, 2006 The Linux Foundation and its contributors.

Everyone is permitted to copy and distribute verbatim copies of this
license document, but changing it is not allowed.


Developer's Certificate of Origin 1.1

By making a contribution to this project, I certify that:

(a) The contribution was created in whole or in part by me and I
    have the right to submit it under the open source license
    indicated in the file; or

(b) The contribution is based upon previous work that, to the best
    of my knowledge, is covered under an appropriate open source
    license and I have the right under that license to submit that
    work with modifications, whether created in whole or in part
    by me, under the same open source license (unless I am
    permitted to submit under a different license), as indicated
    in the file; or

(c) The contribution was provided directly to me by some other
    person who certified (a), (b) or (c) and I have not modified
    it.

(d) I understand and agree that this project and the contribution
    are public and that a record of the contribution (including all
    personal information I submit with it, including my sign-off) is
    maintained indefinitely and may be redistributed consistent with
    this project or the open source license(s) involved.```
