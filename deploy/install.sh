#!/bin/sh
# Installs supersonic as an artist's origin on a fresh Debian or Ubuntu
# server: the binary, a system user, a systemd service, a firewall rule
# and daily updates. Run as root. Read docs/runbook-first-deployment.md
# first.
#
#   install.sh --binary ./supersonic            a binary you built or copied
#   install.sh                                  the latest release from GitHub
#   install.sh --version v0.1.0                 that release
#
# Or in one line, on the server, as root (TAG is a release, e.g. v0.1.0):
#   curl -fsSL https://github.com/sebastyijan-fi/supersonic/releases/download/TAG/install.sh | sh -s -- --version TAG
#
# Options:
#   --name "NAME"            what the server is called (asked if not given)
#   --contact ADDRESS        where notices about what it hosts are sent: an
#                            email address or an https:// URL. PUBLIC: it is
#                            shown to everyone who sees the server. (Asked
#                            if not given; may be left empty, and then no
#                            index lists the server.)
#   --port N                 UDP port to listen on (default 47800)
#   --public-address IP      the address listeners reach this server at
#                            (default: the address of the default route)
#   --enable-firewall        turn ufw on if it is off (SSH is allowed first)
#   --no-firewall            leave the firewall alone
#   --no-updates             do not install the daily update timer
#   --rollback               put back the binary that was there before
#   --uninstall              remove the service and the binary; keep the data
#
# Running it again changes the settings and keeps the data and the
# server's identity.
set -eu

REPO="${SUPERSONIC_REPO:-sebastyijan-fi/supersonic}"
PORT=47800
PUBLIC=""
BINARY=""
VERSION=""
FIREWALL=rule
UPDATES=yes
ACTION=install
NAME=""
CONTACT=""
NAME_GIVEN=no
CONTACT_GIVEN=no
# The key releases are signed with (minisign), base64, one line. Empty:
# releases are not signed yet, and only checksums are checked.
RELEASE_KEY="${SUPERSONIC_RELEASE_KEY:-}"
HERE=$(cd "$(dirname "$0")" && pwd)

die() { echo "install.sh: $*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --binary) BINARY="${2:?}"; shift 2 ;;
        --version) VERSION="${2:?}"; shift 2 ;;
        --port) PORT="${2:?}"; shift 2 ;;
        --public-address) PUBLIC="${2:?}"; shift 2 ;;
        --enable-firewall) FIREWALL=enable; shift ;;
        --no-firewall) FIREWALL=no; shift ;;
        --no-updates) UPDATES=no; shift ;;
        --rollback) ACTION=rollback; shift ;;
        --uninstall) ACTION=uninstall; shift ;;
        --name) NAME="${2?}"; NAME_GIVEN=yes; shift 2 ;;
        --contact) CONTACT="${2?}"; CONTACT_GIVEN=yes; shift 2 ;;
        -h|--help) sed -n '2,36p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) die "unknown option $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "run as root"
command -v systemctl >/dev/null || die "this needs systemd"
[ -f /etc/debian_version ] || die "this is written for Debian and Ubuntu"
case "$PORT" in ''|*[!0-9]*) die "--port takes a number" ;; esac
[ "$PORT" -ge 1 ] && [ "$PORT" -le 65535 ] || die "--port is out of range"

BIN=/usr/local/bin/supersonic
STATE=/var/lib/supersonic-install
UNIT=/etc/systemd/system

if [ "$ACTION" = rollback ]; then
    [ -f "$BIN.previous" ] || die "there is no earlier binary to go back to"
    mv -f "$BIN.previous" "$BIN"
    [ -f "$STATE/version.previous" ] && mv -f "$STATE/version.previous" "$STATE/version"
    # Or the timer would put the newer one straight back.
    systemctl disable --now supersonic-update.timer 2>/dev/null || true
    systemctl restart supersonic-origin
    echo "went back to the earlier binary. Automatic updates are now off;"
    echo "turn them on again with: systemctl enable --now supersonic-update.timer"
    exit 0
fi

if [ "$ACTION" = uninstall ]; then
    systemctl disable --now supersonic-origin supersonic-update.timer 2>/dev/null || true
    rm -f "$UNIT/supersonic-origin.service" "$UNIT/supersonic-update.service" \
        "$UNIT/supersonic-update.timer" "$BIN" "$BIN.previous" \
        /usr/local/bin/supersonic-pairing-code /usr/local/bin/supersonic-operator-reset
    rm -rf /usr/local/lib/supersonic /etc/supersonic "$STATE"
    systemctl daemon-reload
    echo "removed. The data, with the server's identity and the releases, is still in"
    echo "/var/lib/supersonic; delete it and the user 'supersonic' yourself if you mean to."
    echo "Firewall rules were left as they are."
    exit 0
fi

# --- the binary -----------------------------------------------------------
command -v curl >/dev/null || { apt-get update -q && apt-get install -y -q curl ca-certificates; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if [ -n "$BINARY" ]; then
    [ -f "$BINARY" ] || die "no file $BINARY"
    cp "$BINARY" "$tmp/supersonic"
    VERSION="local"
else
    ASSET="supersonic-$(uname -m)-linux"
    if [ -z "$VERSION" ]; then
        VERSION=$(curl -fsSL --proto '=https' --tlsv1.2 --max-time 30 \
            "https://api.github.com/repos/$REPO/releases/latest" \
            | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1) || VERSION=""
        [ -n "$VERSION" ] || die "no release found for $REPO; build a binary and use --binary"
    fi
    case "$VERSION" in *[!A-Za-z0-9._-]*) die "odd version $VERSION" ;; esac
    base="https://github.com/$REPO/releases/download/$VERSION"
    curl -fsSL --proto '=https' --tlsv1.2 --max-time 600 -o "$tmp/$ASSET" "$base/$ASSET"
    curl -fsSL --proto '=https' --tlsv1.2 --max-time 60 -o "$tmp/SHA256SUMS" "$base/SHA256SUMS"
    # The list of checksums is what is signed; everything else is
    # checked against the list.
    if [ -n "$RELEASE_KEY" ]; then
        command -v minisign >/dev/null || { apt-get update -q && apt-get install -y -q minisign; }
        curl -fsSL --proto '=https' --tlsv1.2 --max-time 60 \
            -o "$tmp/SHA256SUMS.minisig" "$base/SHA256SUMS.minisig" \
            || die "this release has no signature; nothing was installed"
        minisign -V -q -P "$RELEASE_KEY" -m "$tmp/SHA256SUMS" -x "$tmp/SHA256SUMS.minisig" \
            || die "the release's signature does not check out; nothing was installed"
        echo "release $VERSION: signature good"
    else
        echo "note: releases are not signed yet; $VERSION is checked against its checksum only"
    fi
    (cd "$tmp" && grep " $ASSET\$" SHA256SUMS | sha256sum -c - >/dev/null) \
        || die "the download does not match its checksum"
    mv "$tmp/$ASSET" "$tmp/supersonic"
    # Run from a pipe, the files that go with this script are not beside
    # it: they come from the same release, checked the same way.
    if [ ! -f "$HERE/supersonic-origin.service" ]; then
        mkdir "$tmp/files"
        for file in update.sh supersonic-origin.service supersonic-update.service \
            supersonic-update.timer; do
            curl -fsSL --proto '=https' --tlsv1.2 --max-time 60 -o "$tmp/files/$file" "$base/$file"
            (cd "$tmp/files" && grep " $file\$" ../SHA256SUMS | sha256sum -c - >/dev/null) \
                || die "$file does not match its checksum"
        done
        HERE="$tmp/files"
    fi
fi
[ -f "$HERE/supersonic-origin.service" ] \
    || die "the service files are not beside this script; run it from deploy/, or without --binary"
chmod 0755 "$tmp/supersonic"
"$tmp/supersonic" --version >/dev/null 2>&1 \
    || die "the binary does not run on this machine (wrong architecture, or built for a newer system)"

# --- the address ----------------------------------------------------------
if [ -z "$PUBLIC" ]; then
    PUBLIC=$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -n 1)
    [ -n "$PUBLIC" ] || die "could not find this server's address; give it with --public-address"
    case "$PUBLIC" in
        10.*|192.168.*|172.1[6-9].*|172.2[0-9].*|172.3[01].*|127.*)
            die "this server's own address ($PUBLIC) is a private one; give the public address with --public-address" ;;
    esac
fi
case "$PUBLIC" in *[!0-9a-fA-F.:]*) die "--public-address takes an IP address" ;; esac
case "$PUBLIC" in *:*) ADDRESS="[$PUBLIC]:$PORT" ;; *) ADDRESS="$PUBLIC:$PORT" ;; esac

# --- what the server says of itself ---------------------------------------
# Asked on the terminal, also when this script comes down a pipe. What
# was set before stays unless something else is given.
kept() { sed -n "s/^$1=\"\(.*\)\"\$/\1/p" /etc/supersonic/origin.env 2>/dev/null | head -n 1; }
ask() {
    # ask VARIABLE "question": reads one line from the terminal.
    if [ -r /dev/tty ] && [ -w /dev/tty ]; then
        printf '%s ' "$2" > /dev/tty
        IFS= read -r answer < /dev/tty || answer=""
        eval "$1=\$answer"
    fi
}
[ "$NAME_GIVEN" = yes ] || NAME=$(kept SUPERSONIC_SERVER_NAME)
[ "$CONTACT_GIVEN" = yes ] || CONTACT=$(kept SUPERSONIC_CONTACT)
if [ -z "$NAME" ] && [ "$NAME_GIVEN" = no ]; then
    ask NAME "What is this server called? (shown to listeners; Enter to skip)"
fi
if [ -z "$CONTACT" ] && [ "$CONTACT_GIVEN" = no ]; then
    echo "Where can somebody write about what this server hosts? An email address or an" > /dev/tty 2>/dev/null || true
    echo "https:// page. It is PUBLIC. Without one the server works, and is not listed publicly." > /dev/tty 2>/dev/null || true
    ask CONTACT "Contact for notices (Enter to skip):"
fi
# Both go into a file systemd reads: one line each, and nothing that
# would end the quotes they are written in.
for value in "$NAME" "$CONTACT"; do
    case "$value" in
        *'"'*|*'\'*|*'$'*|*'`'*) die "the name and the contact cannot contain \" \\ \$ or \`" ;;
    esac
    [ "$(printf '%s' "$value" | wc -l)" -eq 0 ] || die "the name and the contact are one line each"
done
[ "${#NAME}" -le 200 ] || die "the name is too long"
case "$CONTACT" in *' '*) die "the contact is one address, without spaces" ;; esac
if [ -n "$CONTACT" ] && [ -z "$NAME" ]; then
    die "a server with a contact needs a name: give --name"
fi

# --- user, files, service -------------------------------------------------
id supersonic >/dev/null 2>&1 || useradd --system --home-dir /var/lib/supersonic \
    --shell /usr/sbin/nologin supersonic
install -d -m 0700 -o supersonic -g supersonic /var/lib/supersonic
install -d -m 0755 /etc/supersonic /usr/local/lib/supersonic "$STATE"

if [ -f "$BIN" ]; then
    cp -p "$BIN" "$BIN.previous"
    [ -f "$STATE/version" ] && cp "$STATE/version" "$STATE/version.previous"
fi
install -m 0755 "$tmp/supersonic" "$BIN.new"
mv -f "$BIN.new" "$BIN"
echo "$VERSION" > "$STATE/version"
# The daily update checks releases against the same key.
if [ -n "$RELEASE_KEY" ]; then
    printf '%s\n' "$RELEASE_KEY" > /etc/supersonic/release.pub
fi

cat > /etc/supersonic/origin.env <<ENV
# Written by install.sh. Change with: install.sh --port N --public-address IP
SUPERSONIC_PORT=$PORT
SUPERSONIC_PUBLIC_ADDRESS=$ADDRESS
# What the server says of itself when it first starts. The contact is
# public. Once the server has started, these are changed from the app
# (Run a server), and what is written here no longer counts.
SUPERSONIC_SERVER_NAME="$NAME"
SUPERSONIC_CONTACT="$CONTACT"
ENV

install -m 0644 "$HERE/supersonic-origin.service" "$UNIT/supersonic-origin.service"
install -m 0755 "$HERE/update.sh" /usr/local/lib/supersonic/update.sh
install -m 0644 "$HERE/supersonic-update.service" "$UNIT/supersonic-update.service"
install -m 0644 "$HERE/supersonic-update.timer" "$UNIT/supersonic-update.timer"

cat > /usr/local/bin/supersonic-pairing-code <<'CODE'
#!/bin/sh
# Asks the running origin for a new pairing code and prints the command
# to run on the artist's machine. The code works once, for 15 minutes.
set -eu
systemctl is-active --quiet supersonic-origin || { echo "the origin is not running" >&2; exit 1; }
systemctl kill -s USR1 supersonic-origin
sleep 1
journalctl -u supersonic-origin -n 40 --no-pager -o cat | grep 'supersonic pair ' | tail -n 1
CODE
chmod 0755 /usr/local/bin/supersonic-pairing-code

cat > /usr/local/bin/supersonic-operator-reset <<'CODE'
#!/bin/sh
# Removes every app that runs this server and prints a new operator
# code: for when the computer that ran it is lost, or the code ran out.
# Artists, invites and music stay. Run as root.
set -eu
systemctl is-active --quiet supersonic-origin || { echo "the origin is not running" >&2; exit 1; }
runuser -u supersonic -- /usr/local/bin/supersonic --data-dir /var/lib/supersonic operator reset
echo "the server's address, for the app:"
journalctl -u supersonic-origin -n 400 --no-pager -o cat | grep '^  link  ' | tail -n 1
CODE
chmod 0755 /usr/local/bin/supersonic-operator-reset

# --- firewall -------------------------------------------------------------
if [ "$FIREWALL" != no ]; then
    if command -v ufw >/dev/null; then
        ufw allow "$PORT/udp" comment 'supersonic origin' >/dev/null
        if ufw status | grep -q '^Status: active'; then
            echo "firewall: UDP $PORT is open"
        elif [ "$FIREWALL" = enable ]; then
            ufw allow OpenSSH >/dev/null 2>&1 || ufw allow 22/tcp >/dev/null
            ufw --force enable >/dev/null
            echo "firewall: turned on; SSH and UDP $PORT are open, everything else is closed"
        else
            echo "firewall: ufw is off, so nothing is blocked. The rule for UDP $PORT is in place"
            echo "          for when it is turned on (--enable-firewall does that, allowing SSH first)."
        fi
    else
        echo "firewall: ufw is not installed; make sure UDP $PORT can reach this server"
    fi
fi
echo "note: a firewall at your provider (a cloud firewall) must let UDP $PORT in as well"

# --- start ----------------------------------------------------------------
systemctl daemon-reload
systemctl enable supersonic-origin >/dev/null 2>&1
SINCE=$(date '+%Y-%m-%d %H:%M:%S')
systemctl restart supersonic-origin
if [ "$UPDATES" = yes ]; then
    systemctl enable --now supersonic-update.timer >/dev/null 2>&1
else
    systemctl disable --now supersonic-update.timer >/dev/null 2>&1 || true
fi
sleep 3
if ! systemctl is-active --quiet supersonic-origin; then
    journalctl -u supersonic-origin -n 30 --no-pager -o cat >&2 || true
    die "the origin did not start; see above"
fi

# Only what this start printed: an operator code from an earlier start
# is no longer the code.
log() { journalctl -u supersonic-origin --since "$SINCE" --no-pager -o cat 2>/dev/null || true; }
LINK=$(log | sed -n 's/^  link  *//p' | tail -n 1)
CODE=$(log | sed -n 's/^  code  *//p' | tail -n 1)

echo
echo "supersonic origin is running ($VERSION), listening on UDP $PORT as $ADDRESS"
echo "  status:        systemctl status supersonic-origin"
echo "  log:           journalctl -u supersonic-origin -f"
echo
if [ -n "$CODE" ]; then
    echo "TO RUN THIS SERVER FROM THE APP"
    echo "  In Supersonic: Run a server, then enter"
    echo "    Server address:  $LINK"
    echo "    Operator code:   $CODE"
    echo "  The code works for one app, for a day, and stops after five wrong tries."
    echo "  For a new one: supersonic-operator-reset"
    echo "  After that you need not log in here again: invites, the server's name and"
    echo "  its contact are all set from the app."
else
    echo "An app already runs this server. Its link, for listeners:"
    echo "    $LINK"
    echo "  To hand it to another app: supersonic-operator-reset"
fi
[ -n "$CONTACT" ] || echo "note: no contact for notices is set; the server works, and is not listed publicly"
