#!/bin/sh
# Replaces /usr/local/bin/supersonic with the latest release of
# supersonic, if it is not the one installed, and restarts the origin.
# Run daily by supersonic-update.timer; safe to run by hand, as root.
#
# What this trusts: the release key in /etc/supersonic/release.pub, if
# the installer put one there: the release's SHA256SUMS must be signed
# with it (minisign), and the binary must match the list. Without that
# file it trusts GitHub, over TLS, and the checksum catches a damaged
# download only, not a compromised repository.
set -eu

REPO="${SUPERSONIC_REPO:-sebastyijan-fi/supersonic}"
ASSET="supersonic-$(uname -m)-linux"
BIN=/usr/local/bin/supersonic
STATE=/var/lib/supersonic-install
mkdir -p "$STATE"

latest=$(curl -fsSL --proto '=https' --tlsv1.2 --max-time 30 \
    "https://api.github.com/repos/$REPO/releases/latest" 2>/dev/null \
    | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1) || latest=""
if [ -z "$latest" ]; then
    echo "no release to be found; nothing to do"
    exit 0
fi
case "$latest" in
    *[!A-Za-z0-9._-]*) echo "odd release name; nothing done" >&2; exit 1 ;;
esac
installed=$(cat "$STATE/version" 2>/dev/null || echo "")
if [ "$latest" = "$installed" ]; then
    echo "already at $latest"
    exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
base="https://github.com/$REPO/releases/download/$latest"
curl -fsSL --proto '=https' --tlsv1.2 --max-time 600 -o "$tmp/$ASSET" "$base/$ASSET"
curl -fsSL --proto '=https' --tlsv1.2 --max-time 60 -o "$tmp/SHA256SUMS" "$base/SHA256SUMS"
if [ -s /etc/supersonic/release.pub ]; then
    curl -fsSL --proto '=https' --tlsv1.2 --max-time 60 \
        -o "$tmp/SHA256SUMS.minisig" "$base/SHA256SUMS.minisig" || {
        echo "release $latest has no signature; nothing changed" >&2
        exit 1
    }
    minisign -V -q -P "$(cat /etc/supersonic/release.pub)" \
        -m "$tmp/SHA256SUMS" -x "$tmp/SHA256SUMS.minisig" || {
        echo "the signature of release $latest does not check out; nothing changed" >&2
        exit 1
    }
fi
(cd "$tmp" && grep " $ASSET\$" SHA256SUMS | sha256sum -c - >/dev/null) || {
    echo "the download does not match its checksum; nothing changed" >&2
    exit 1
}
chmod 0755 "$tmp/$ASSET"
"$tmp/$ASSET" --version >/dev/null || {
    echo "the new binary does not run here; nothing changed" >&2
    exit 1
}

# Keep the one that worked, to go back to.
[ -f "$BIN" ] && cp -p "$BIN" "$BIN.previous"
[ -n "$installed" ] && echo "$installed" > "$STATE/version.previous"
install -m 0755 "$tmp/$ASSET" "$BIN.new"
mv -f "$BIN.new" "$BIN"
echo "$latest" > "$STATE/version"
if systemctl is-enabled --quiet supersonic-origin 2>/dev/null; then
    systemctl restart supersonic-origin
    sleep 5
    if ! systemctl is-active --quiet supersonic-origin; then
        echo "the origin did not start on $latest; going back" >&2
        mv -f "$BIN.previous" "$BIN"
        [ -f "$STATE/version.previous" ] && mv -f "$STATE/version.previous" "$STATE/version"
        systemctl restart supersonic-origin
        exit 1
    fi
fi
echo "updated to $latest"
