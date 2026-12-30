#!/bin/sh
set -eu

cd "$(dirname "$0")"
bin="$HOME/.local/bin/acl"
skill="${CODEX_HOME:-$HOME/.codex}/skills/ardor-acl"

if [ "$#" -gt 1 ] || { [ "$#" -eq 1 ] && [ "$1" != "--skill" ]; }; then
    echo 'Usage: sh install.sh [--skill]' >&2
    exit 2
fi
if [ -e "$bin" ] || [ -L "$bin" ]; then
    echo "Already exists: $bin" >&2
    exit 1
fi

./bin/acl --version
mkdir -p "$(dirname "$bin")"
if [ "${1:-}" = "--skill" ]; then
    mkdir -p "$(dirname "$skill")"
    # Only roll back a directory this invocation created. mkdir also rejects symlinks.
    mkdir "$skill"
    trap 'rm -rf -- "$skill"' EXIT
    cp -R skills/ardor-acl/. "$skill/"
fi
install -m 755 bin/acl "$bin"
trap - EXIT
echo "Installed $bin"
if [ "${1:-}" = "--skill" ]; then
    echo "Installed $skill"
fi
