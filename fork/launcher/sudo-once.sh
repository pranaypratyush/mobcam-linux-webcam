#!/usr/bin/env bash
# One-time, needs sudo: make the Mobcam virtual camera permanent (survives reboot). Review, then run: bash sudo-once.sh
set -euo pipefail
echo 'options v4l2loopback devices=3 video_nr=10,11,20 card_label="OBS Virtual Camera,Telescope,Mobcam" exclusive_caps=1,1,1' | sudo tee /etc/modprobe.d/99-telescope-v4l2loopback.conf
echo "Done. Reboot (or unload and reload v4l2loopback) to apply."
