#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=fork/common.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/common.sh"
prefix=${PODCAST_CAM_HOME:-$HOME/.local/share/podcast-cam}

upstream=$(upstream_head) || die 'Could not read upstream master from the 5950X.'
[[ "$upstream" =~ ^[0-9a-f]{40}$ ]] || die 'Upstream master did not return a commit.'
mirror=$(git_local rev-parse --verify refs/heads/upstream-main)
topic=$(git_local rev-parse --verify refs/heads/mobcam-topic)
tools=$(git_local rev-parse --verify refs/heads/fork-tools)
bridge_pin=$(git_local show "$tools:fork/mobcam.pin")
installed=unknown
if [[ -x "$prefix/bin/telescope-rs" && -s "$prefix/bin/telescope-rs.sha" ]]; then
    installed=$(<"$prefix/bin/telescope-rs.sha")
fi

if [[ "$mirror" == "$upstream" ]]; then
    new=0
elif git_local cat-file -e "$upstream^{commit}" 2>/dev/null; then
    new=$(git_local rev-list --count "$mirror..$upstream")
else
    # Count using the canonical clone's objects. Fetch a missing tip into
    # scratch so a status check leaves the canonical clone's refs alone.
    new=$(remote_shell "bash -s -- '$mirror' '$upstream'" <<'REMOTE'
set -euo pipefail
canonical="$HOME/wd/Telescope"
if git -C "$canonical" cat-file -e "$2^{commit}" 2>/dev/null; then
    git -C "$canonical" rev-list --count "$1..$2"
    exit
fi
scratch=$(mktemp -d /srv/scratch/telescope/status.XXXXXXXX)
trap 'rm -rf -- "$scratch"' EXIT
export GIT_ALTERNATE_OBJECT_DIRECTORIES
GIT_ALTERNATE_OBJECT_DIRECTORIES=$(git -C "$canonical" rev-parse --path-format=absolute --git-path objects)
git init -q --bare "$scratch"
git -C "$scratch" update-ref refs/heads/mirror "$1"
git -C "$scratch" fetch --quiet --no-tags --filter=blob:none "$(git -C "$canonical" remote get-url origin)" "$2"
git -C "$scratch" rev-list --count "$1..$2"
REMOTE
    ) || die 'Could not count the new upstream commits on the 5950X.'
fi
due=no
if [[ "$upstream" != "$mirror" || "$tools" != "$installed" ]]; then
    due=yes
fi
printf 'Upstream master     %s\nLocal upstream-main %s\nNew upstream commits %s\nMobcam topic         %s\nMobcam bridge pin    %s\nInstalled source     %s\nUpdate due           %s\n' \
    "$upstream" "$mirror" "$new" "$topic" "$bridge_pin" "$installed" "$due"
