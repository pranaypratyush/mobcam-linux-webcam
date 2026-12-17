#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=fork/common.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/common.sh"
prefix=${PODCAST_CAM_HOME:-$HOME/.local/share/podcast-cam}
build_root=/srv/scratch/telescope

[[ $# == 0 ]] || die 'Usage: fork/build-mobcam-bridge.sh'
pin=$(<"$fork_dir/mobcam.pin")
[[ "$pin" =~ ^[0-9a-f]{40}$ ]] || die 'fork/mobcam.pin must contain one full commit ID.'
mkdir -p -- "$prefix/bin"
stage=$(mktemp -d "$prefix/.bridge-install.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
work=$(remote_shell "mktemp -d '$build_root/mobcam-bridge.XXXXXXXX'")
[[ "$work" =~ ^/srv/scratch/telescope/mobcam-bridge\.[a-zA-Z0-9]+$ ]] || die 'Unexpected scratch path.'

remote_shell "bash -s -- '$work' '$pin'" <<'REMOTE'
set -euo pipefail
work=$1
pin=$2
git clone --no-checkout https://github.com/eerimoq/mobcam.git "$work/src"
git -C "$work/src" checkout --detach "$pin"
free_home() { df -B1 --output=avail /home | tail -1; }
if (( $(free_home) < 160 * 1024**3 )); then
    echo 'Build requires at least 160 GiB free in /home on the 5950X.' >&2
    exit 1
fi
export CARGO_BUILD_JOBS=6 CARGO_TARGET_DIR="$work/target"
cd "$work/src"
setsid nice -n 19 ionice -c3 cargo build --release --locked --bin mobcam-virtualcam &
build_pid=$!
trap 'kill -TERM -- "-$build_pid" 2>/dev/null || true' EXIT
while kill -0 "$build_pid" 2>/dev/null; do
    if (( $(free_home) < 160 * 1024**3 )); then
        echo 'Build stopped because /home crossed the 160 GiB floor.' >&2
        exit 1
    fi
    sleep 5
done
wait "$build_pid"
trap - EXIT
REMOTE
scp -q "$host:$work/target/release/mobcam-virtualcam" "$stage/mobcam-virtualcam"
exec 9>"$prefix/.install.lock"
flock 9
install_binary "$stage/mobcam-virtualcam" "$prefix/bin/mobcam-virtualcam" "$stage"
printf 'Installed Mobcam bridge %s at %s\n' "$pin" "$prefix/bin/mobcam-virtualcam"
