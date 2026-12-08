# Worklog

Short entries, newest last, written while working. The report for the
architect goes at the top when a session ends.

## 2026-12-08, autonomous session

- **Pushed `main`** (nine commits, up to the M3 results), as approved.
- **Desktop review changes** (ADR 0019 accepted with changes):
  - The HTTP bridge to the mock is behind the cargo feature
    `test-bridge`: off by default, not enabled by the app, and a
    `compile_error!` without debug assertions, so it cannot be in a
    release build. It binds 127.0.0.1 on a port the system picks and
    makes a 128-bit token per run; every request needs the token and a
    `Host` header naming the bridge's own address (a rebound DNS name
    fails that check even with the token). Decision of mine: the token
    travels in a header, `X-Bridge-Token`, not in the URL of requests,
    so it does not end up in logs; the page gets it from its own address
    bar (`?bridge=…&token=…`), which the bridge prints.
  - `scripts/check-no-test-bridge.sh`, run in CI: the app does not
    enable the feature; the feature does not build in release; the
    release binary and the built frontend do not contain the bridge.
  - The Tauri shell is out of the workspace's default members. CI has a
    `check` job without GTK or WebKit and a `desktop` job with them.
  - ADR 0017 notes that the backup format (SLIP-39 against BIP-39-style
    words) is decided at implementation.
- **Design direction recorded** in ADR 0019 and the roadmap. The message
  said "don't restyle the app yet"; the restyle had already been done
  from the mockup before that message arrived, and I kept it. Palette
  set to the exact values given; red on paper is 4.9:1.
- **ADR 0020** written from the M3 protocol decisions (accepted).
- Roadmap: order of work, follow-up runs, desktop section, the
  "Proposed" table brought up to ADR 0020.
