#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=fork/common.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/common.sh"

case "${1:-}" in
    ''|--no-build) [[ $# -le 1 ]] || die 'Usage: fork/update.sh [--no-build]' ;;
    *) die 'Usage: fork/update.sh [--no-build]' ;;
esac
[[ -z $(git_local status --porcelain) ]] || die 'Commit or stash worktree changes before updating.'
[[ ! -e $(git_local rev-parse --path-format=absolute --git-path rebase-merge) &&
   ! -e $(git_local rev-parse --path-format=absolute --git-path rebase-apply) ]] ||
    die 'Finish the current rebase before updating.'

mirror=$(git_local rev-parse --verify refs/heads/upstream-main)
topic=$(git_local rev-parse --verify refs/heads/mobcam-topic)
tools=$(git_local rev-parse --verify refs/heads/fork-tools)
[[ $(git_local remote get-url origin) == "$host:"* ]] ||
    die 'Point origin at the canonical Telescope clone on the 5950X.'
ssh "$host" 'git -C "$HOME/wd/Telescope" fetch origin'
git_local fetch --no-tags --refmap= origin refs/remotes/origin/master
upstream=$(git_local rev-parse --verify 'FETCH_HEAD^{commit}')
git_local merge-base --is-ancestor "$mirror" "$upstream" ||
    die 'Upstream master moved sideways. Inspect both histories before updating the mirror.'
git_local merge-base --is-ancestor "$mirror" "$topic" &&
    git_local merge-base --is-ancestor "$topic" "$tools" &&
    [[ $(git_local rev-list --count "$topic..$tools") == 2 ]] ||
    die 'Expected mobcam-topic on upstream-main and two fork-tools commits on mobcam-topic.'

if [[ "$mirror" != "$upstream" ]]; then
    original=$(git_local symbolic-ref -q --short HEAD || git_local rev-parse HEAD)
    other=$(git_local worktree list --porcelain |
        awk -v repo="$repo" '/^worktree / { here = substr($0, 10) == repo }
            !here && /^branch refs\/heads\/(upstream-main|mobcam-topic|fork-tools)$/ { print $2 }')
    [[ -z "$other" ]] || die "Switch away from managed branches in the other worktree: $other"
    name=$(git_local show -s --format=%cn "$tools")
    email=$(git_local show -s --format=%ce "$tools")
    rebase() {
        git -C "$repo" -c user.name="$name" -c user.email="$email" rebase --onto "$@"
    }
    restore() {
        if [[ -e $(git_local rev-parse --path-format=absolute --git-path rebase-merge) ||
              -e $(git_local rev-parse --path-format=absolute --git-path rebase-apply) ]]; then
            git_local rebase --abort
        fi
        git_local checkout --quiet "$original"
    }
    trap restore EXIT
    git_local switch --detach "$topic"
    if ! rebase "$upstream" "$mirror"; then
        die 'Mobcam topic rebase failed. Resolve it on a temporary branch before advancing the stack.'
    fi
    new_topic=$(git_local rev-parse HEAD)
    git_local switch --detach "$tools"
    if ! rebase "$new_topic" "$topic"; then
        die 'Fork tools rebase failed. Resolve it on a temporary branch before advancing the stack.'
    fi
    new_tools=$(git_local rev-parse HEAD)
    git_local update-ref --stdin <<EOF
start
update refs/heads/upstream-main $upstream $mirror
update refs/heads/mobcam-topic $new_topic $topic
update refs/heads/fork-tools $new_tools $tools
prepare
commit
EOF
    restore
    trap - EXIT
fi

printf 'Mirror at %s\n' "$upstream"
if [[ "${1:-}" != --no-build ]]; then
    "$fork_dir/build.sh"
fi
