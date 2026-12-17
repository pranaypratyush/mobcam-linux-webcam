# Podcast camera: iPhone (Moblin, USB) -> Mobcam bridge -> Telescope -> call app

## Every day (3 steps)
1. Plug the iPhone into a USB-A port (Lightning cable). Unlock it once.
2. Phone: open Moblin, start the Mobcam stream. Settings: 1080p, 30 fps, H.264 (Baseline is fine for lowest delay; use ~12 Mbit/s), low-light boost OFF, keep the screen on.
3. Laptop: run `podcast-cam` (or the "Podcast Camera" launcher). Telescope opens.
   In Telescope: Source -> Webcam -> Mobcam -> Start. In the call/recording app choose the camera named "Telescope".

`podcast-cam doctor` prints a checklist with the exact fix for anything wrong. `podcast-cam logs` shows the bridge log. `podcast-cam down` stops the bridge.

## One-time (needs your sudo, already done today for this boot)
`bash ~/.local/share/podcast-cam/sudo-once.sh` then reboot: makes the Mobcam virtual camera permanent (today it was added by hand and is lost at reboot).

## What uses the GPU
- Bridge: decodes phone video on the NVIDIA RTX 3060 hardware decoder (h264_cuvid); verified via nvidia-smi.
- Telescope: draws and applies effects on the RTX 3060 over Vulkan (verified: window graphics card = RTX 3060).
- Not GPU: the "high quality cutout" (background matting) runs on the CPU in this Telescope version.
- Bridge noise "failed to open h264_v4l2m2m / h264_amf" is harmless: it tries those first, then falls to the NVIDIA decoder.

## Known limits
- Telescope's own Mobcam/USB path is capped at 1080p; this stock route also works best at 1080p.
- No phone microphone (bridge runs --no-audio). Use another microphone.
- Moblin delivers 24 fps instead of 30 when low-light boost is on.
- HEVC works too (bridge handles it); not needed at 1080p over USB.

## Where things are
Binaries, libraries and UI: ~/.local/share/podcast-cam/{bin,lib}. Bridge service: ~/.config/systemd/user/mobcam-bridge.service.
The installed Telescope source commit is in `~/.local/share/podcast-cam/bin/telescope-rs.sha`.
