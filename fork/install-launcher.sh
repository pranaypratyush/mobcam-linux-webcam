#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=fork/common.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/common.sh"
prefix=${PODCAST_CAM_HOME:-$HOME/.local/share/podcast-cam}

[[ $# == 0 ]] || die 'Usage: fork/install-launcher.sh'
if [[ -v PODCAST_CAM_HOME && "$prefix" != "$HOME/.local/share/podcast-cam" ]]; then
    bin="$prefix/launcher/bin"
    systemd="$prefix/launcher/systemd"
    applications="$prefix/launcher/applications"
else
    bin="$HOME/.local/bin"
    systemd="$HOME/.config/systemd/user"
    applications="$HOME/.local/share/applications"
fi

put() {
    local name=$1 destination=$2 mode=$3 source_file
    source_file="$fork_dir/launcher/$name"
    mkdir -p -- "$(dirname -- "$destination")"
    if [[ -e "$destination" ]]; then
        if cmp -s -- "$source_file" "$destination"; then
            return
        fi
        if [[ -e "$destination.bak" ]]; then
            die "Move $destination.bak aside before replacing $destination."
        fi
        cp -p -- "$destination" "$destination.bak"
    fi
    install -m "$mode" -- "$source_file" "$destination"
}
put podcast-cam "$bin/podcast-cam" 755
put mobcam-bridge.service "$systemd/mobcam-bridge.service" 644
put podcast-cam.desktop "$applications/podcast-cam.desktop" 644
put README.md "$prefix/README.md" 644
put sudo-once.sh "$prefix/sudo-once.sh" 755
printf 'Launcher files installed for %s\n' "$prefix"
