#!/usr/bin/env bash
# Installs or updates Verso Reader to the latest GitHub release:
#   curl -fsSL https://raw.githubusercontent.com/MohammedAlimUddin/VersoReader/main/scripts/update.sh | bash
set -euo pipefail

# Wrapped in a function so a partly downloaded script never runs.
main() {
    local repo="https://github.com/MohammedAlimUddin/VersoReader"
    local archive="verso-reader-linux-x86_64.tar.gz"

    if [ "$(uname -s)-$(uname -m)" != "Linux-x86_64" ]; then
        echo "Error: Verso Reader releases are only built for 64-bit x86 Linux." >&2
        exit 1
    fi

    # Resolve the tag once so the archive and checksum come from the same release
    local tag
    tag="$(curl -fsSL -o /dev/null -w '%{url_effective}' "$repo/releases/latest")"
    tag="${tag##*/}"

    TMP_DIR="$(mktemp -d)"
    trap 'rm -rf "$TMP_DIR"' EXIT
    cd "$TMP_DIR"

    echo "Downloading Verso Reader $tag..."
    curl -fsSL -O "$repo/releases/download/$tag/$archive"
    curl -fsSL -O "$repo/releases/download/$tag/$archive.sha256"
    sha256sum -c "$archive.sha256"

    tar -xzf "$archive"
    bash verso-reader/install.sh

    echo ""
    echo "Verso Reader $tag is installed. If it is open, close all its windows and start it again."
}

main
