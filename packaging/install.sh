#!/bin/sh
# AionDB binary installer.
#
# Downloads a released aiondb binary archive from GitHub Releases, verifies
# its SHA-256 checksum, and installs the binary into a user-writable
# directory. No sudo, no system-wide changes.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/ayoubnabil/aiondb/main/packaging/install.sh | sh
#   sh install.sh [version]
#
# Environment:
#   AIONDB_VERSION      release tag to install (e.g. v0.5.0); default: latest release
#   AIONDB_INSTALL_DIR  install directory; default: ~/.local/bin
#   AIONDB_REPO         GitHub repository; default: ayoubnabil/aiondb
#
# Supported platforms: linux x86_64, linux aarch64, macos arm64.

set -eu

REPO="${AIONDB_REPO:-ayoubnabil/aiondb}"
INSTALL_DIR="${AIONDB_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${AIONDB_VERSION:-${1:-}}"

fail() {
    printf 'install.sh: error: %s\n' "$*" >&2
    exit 1
}

command -v curl >/dev/null 2>&1 || fail "curl is required"
command -v tar >/dev/null 2>&1 || fail "tar is required"

os=$(uname -s)
machine=$(uname -m)
case "$os" in
    Linux) os=linux ;;
    Darwin) os=macos ;;
    *) fail "unsupported operating system: $os (supported: Linux, Darwin)" ;;
esac
case "$os/$machine" in
    linux/x86_64) arch=x86_64 ;;
    linux/aarch64 | linux/arm64) arch=aarch64 ;;
    macos/arm64 | macos/aarch64) arch=arm64 ;;
    *) fail "unsupported platform: $os $machine (supported: linux x86_64, linux aarch64, macos arm64)" ;;
esac

if [ -z "$VERSION" ]; then
    VERSION=$(curl -fsSL --proto '=https' --tlsv1.2 \
        "https://api.github.com/repos/$REPO/releases/latest" |
        sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' |
        head -n 1) || fail "could not query https://api.github.com/repos/$REPO/releases/latest"
    [ -n "$VERSION" ] || fail "could not resolve the latest release tag; pass one explicitly, e.g. AIONDB_VERSION=v0.5.0"
fi
case "$VERSION" in
    v*) ;;
    *) VERSION="v$VERSION" ;;
esac

basename="aiondb-${VERSION#v}-${os}-${arch}"
archive="$basename.tar.gz"
base_url="https://github.com/$REPO/releases/download/$VERSION"

tmpdir=$(mktemp -d) || fail "could not create a temporary directory"
trap 'rm -rf "$tmpdir"' EXIT

printf 'Downloading %s (%s) ...\n' "$archive" "$base_url"
curl -fSL --proto '=https' --tlsv1.2 -o "$tmpdir/$archive" "$base_url/$archive" ||
    fail "download failed: $base_url/$archive (does release $VERSION ship a $os-$arch binary?)"
curl -fsSL --proto '=https' --tlsv1.2 -o "$tmpdir/$archive.sha256" "$base_url/$archive.sha256" ||
    fail "download failed: $base_url/$archive.sha256"

printf 'Verifying checksum ...\n'
if command -v sha256sum >/dev/null 2>&1; then
    (cd "$tmpdir" && sha256sum -c "$archive.sha256" >/dev/null) || fail "SHA-256 checksum verification failed for $archive"
elif command -v shasum >/dev/null 2>&1; then
    (cd "$tmpdir" && shasum -a 256 -c "$archive.sha256" >/dev/null) || fail "SHA-256 checksum verification failed for $archive"
else
    fail "neither sha256sum nor shasum is available to verify the download"
fi

tar -xzf "$tmpdir/$archive" -C "$tmpdir"
[ -f "$tmpdir/$basename/aiondb" ] || fail "unexpected archive layout: $basename/aiondb not found"

mkdir -p "$INSTALL_DIR" || fail "could not create $INSTALL_DIR"
cp "$tmpdir/$basename/aiondb" "$INSTALL_DIR/aiondb.tmp.$$"
chmod 0755 "$INSTALL_DIR/aiondb.tmp.$$"
mv "$INSTALL_DIR/aiondb.tmp.$$" "$INSTALL_DIR/aiondb"

installed_version=$("$INSTALL_DIR/aiondb" --version) || fail "installed binary failed to run: $INSTALL_DIR/aiondb --version"

printf '\nInstalled %s to %s\n' "$installed_version" "$INSTALL_DIR/aiondb"
# The literal $PATH in the hint is intentional.
# shellcheck disable=SC2016
case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *) printf '\nNOTE: %s is not on your PATH. Add it, e.g.:\n  export PATH="%s:$PATH"\n' "$INSTALL_DIR" "$INSTALL_DIR" ;;
esac
printf '\nNext steps:\n'
printf '  export AIONDB_BOOTSTRAP_USER=admin\n'
printf "  export AIONDB_BOOTSTRAP_PASSWORD='ReplaceWithLongUniquePassword42!'\n"
printf '  %s --ephemeral\n' "$INSTALL_DIR/aiondb"
printf '\nThen connect with:\n'
# The variables must expand in the user's shell, not here.
# shellcheck disable=SC2016
printf '  PGPASSWORD="$AIONDB_BOOTSTRAP_PASSWORD" psql "host=127.0.0.1 port=5432 dbname=default user=$AIONDB_BOOTSTRAP_USER sslmode=disable"\n'
printf '\nDocumentation: https://github.com/%s/tree/main/packaging\n' "$REPO"
