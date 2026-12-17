#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=fork/common.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/common.sh"
prefix=${PODCAST_CAM_HOME:-$HOME/.local/share/podcast-cam}
build_root=/srv/scratch/telescope

usage='Usage: fork/build.sh [--now | --install-from PREFIX]'
sha=$(git_local rev-parse --verify refs/heads/fork-tools)
mkdir -p -- "$prefix/bin" "$prefix/lib"
stage=$(mktemp -d "$prefix/.telescope-install.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT

case "${1:-}" in
    --install-from)
        [[ $# == 2 && -f "$2/bin/telescope-rs.sha" && $(<"$2/bin/telescope-rs.sha") == "$sha" ]] ||
            die 'The staged install must match the current fork-tools commit.'
        cp -a -- "$2/bin/telescope-rs" "$2/bin/ui-kit" "$stage/"
        cp -a -- "$2/lib/"*.so* "$stage/"
        ;;
    ''|--now)
        [[ $# -le 1 ]] || die "$usage"
        # Quiet hours on the build host, in its local time.
        hour=$(remote_shell date +%H)
        [[ "$hour" =~ ^[0-9]{2}$ ]] || die 'Could not determine the build host time.'
        if [[ "${1:-}" != --now ]] && (( 10#$hour >= 8 && 10#$hour < 22 )); then
            die 'Build window is 22:00–08:00 on the 5950X. Use --now for an immediate build.'
        fi
        stamp=$(date -u +%Y%m%dT%H%M%SZ)
        work=$(remote_shell "mktemp -d '$build_root/telescope-$stamp.XXXXXXXX'")
        [[ "$work" =~ ^/srv/scratch/telescope/telescope-[0-9TZ]+\.[a-zA-Z0-9]+$ ]] || die 'Unexpected scratch path.'
        target=${TELESCOPE_FORK_TARGET_DIR:-$work/target}
        [[ "$target" =~ ^/srv/scratch/telescope/[a-zA-Z0-9_./-]+$ && "$target" != *..* ]] ||
            die 'Set TELESCOPE_FORK_TARGET_DIR to a scratch path under /srv/scratch/telescope.'
        git_local archive "$sha" | remote_shell "tar -xm -C '$work'"
        remote_shell "bash -s -- '$work' '$target'" <<'REMOTE'
set -euo pipefail
work=$1
export CARGO_TARGET_DIR=$2 CARGO_BUILD_JOBS=6
FF=/srv/scratch/telescope/telescope-moblin-b1/ff8
export RUSTFLAGS="-Lnative=$FF/lib" FFMPEG_DIR="$FF" PKG_CONFIG_PATH="$FF/lib/pkgconfig" LD_LIBRARY_PATH="$FF/lib"
free_home() { df -B1 --output=avail /home | tail -1; }
if (( $(free_home) < 160 * 1024**3 )); then
    echo 'Build requires at least 160 GiB free in /home on the 5950X.' >&2
    exit 1
fi
cd "$work/rust"
setsid nice -n 19 ionice -c3 cargo build --release --locked -p telescope-app &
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
mkdir -- "$work/bundle"
cp -a -- "$CARGO_TARGET_DIR/release/telescope-rs" crates/ui-kit/ui "$work/bundle/"
mv -- "$work/bundle/ui" "$work/bundle/ui-kit"
cp -a -- "$FF/lib/"*.so* "$work/bundle/"
REMOTE
        remote_shell "tar -c -C '$work/bundle' ." | tar -x -C "$stage"
        ;;
    *) die "$usage" ;;
esac

[[ $(git_local rev-parse refs/heads/fork-tools) == "$sha" ]] ||
    die 'The fork-tools head changed during the build. Run the build again for the new head.'
[[ -x "$stage/telescope-rs" && -f "$stage/ui-kit/ui-kit.slint" && -e "$stage/libavcodec.so" ]] ||
    die 'The build bundle is missing the binary, UI kit, or FFmpeg libraries.'
exec 9>"$prefix/.install.lock"
flock 9
for lib in "$stage/"*.so*; do
    mv -Tf -- "$lib" "$prefix/lib/${lib##*/}"
done
if ! diff -qr -- "$stage/ui-kit" "$prefix/bin/ui-kit" >/dev/null 2>&1; then
    if [[ -e "$prefix/bin/ui-kit" ]]; then
        mv -T -- "$prefix/bin/ui-kit" "$stage/previous-ui-kit"
    fi
    if ! mv -T -- "$stage/ui-kit" "$prefix/bin/ui-kit"; then
        if [[ -e "$stage/previous-ui-kit" ]]; then
            mv -T -- "$stage/previous-ui-kit" "$prefix/bin/ui-kit"
        fi
        die 'Could not install the UI kit.'
    fi
fi
install_binary "$stage/telescope-rs" "$prefix/bin/telescope-rs" "$stage"
printf '%s\n' "$sha" > "$stage/source-sha"
mv -Tf -- "$stage/source-sha" "$prefix/bin/telescope-rs.sha"
printf 'Installed %s at %s\n' "$sha" "$prefix/bin/telescope-rs"
