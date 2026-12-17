#!/usr/bin/env bash
set -euo pipefail

host=cachyos-5950x
fork_dir=$(dirname -- "${BASH_SOURCE[0]}")
repo=$(git -C "$fork_dir" rev-parse --show-toplevel)

die() { printf '%s\n' "$*" >&2; exit 1; }
git_local() { git -C "$repo" "$@"; }
# Local arguments are intentionally expanded before SSH sends the command.
# shellcheck disable=SC2029
remote_shell() { ssh "$host" "$@"; }
upstream_head() {
    ssh "$host" 'git -C "$HOME/wd/Telescope" ls-remote origin refs/heads/master' |
        awk '$2 == "refs/heads/master" { print $1 }'
}

install_binary() {
    local source=$1 dest=$2 stage=$3
    if [[ -f "$dest" ]] && cmp -s "$source" "$dest"; then
        return
    fi
    install -m 755 "$source" "$stage/binary"
    if [[ -f "$dest" ]]; then
        cp -p -- "$dest" "$stage/previous"
        mv -Tf -- "$stage/previous" "$dest.prev"
    fi
    mv -Tf -- "$stage/binary" "$dest"
}
