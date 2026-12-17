<!-- covers: fork rust/crates/link/src/mobcam; checked: 7fc23ef46 -->
# mobcam-linux-webcam

Use your iPhone as a high-quality Linux webcam over USB, with video decoded on your NVIDIA GPU and one command to start.

## What you get

- Use the free Moblin app and the Mobcam bridge to send video from your iPhone over USB.
- Select the virtual camera named **Telescope** in your call or recording app.
- Decode video on NVIDIA hardware and draw effects on the GPU. Use your usual microphone.
- Start the setup with `podcast-cam` and keep the fork current with the update and build scripts.

## How it works

```text
iPhone (Moblin) --USB--> Mobcam bridge (GPU decode)
  --> virtual camera "Mobcam" --> Telescope (effects)
  --> virtual camera "Telescope" --> call or recording app
```

## Quick start

With the app, bridge and launcher installed, run `bash ~/.local/share/podcast-cam/sudo-once.sh` once to set up the virtual cameras, then reboot.

1. Plug in the iPhone, unlock it and tap **Trust** if prompted.
2. In Moblin, start the Mobcam stream at **1080p, 30 fps, H.264**, with low-light boost off.
3. Run `podcast-cam`, then select **Telescope** as the camera in your call or recording app.

Run `podcast-cam doctor` for the setup checklist.

## Measured so far

A 1080p30 H.264 run on one Linux laptop with an RTX 3060 produced about 30 fps. The desktop app used about 15% of one CPU core. With low-light boost on, the phone can deliver 24 fps. The supported path currently goes up to 1080p with H.264.

## Status and roadmap

The current route uses the stock Webcam source through the bridge. The native USB source is in progress, with the Mobcam parser and H.264 adapter on `mobcam-topic`. HEVC support is planned. Linux is the only target, and the NVIDIA path is the one tested so far.

## Staying current

- `fork/status.sh` compares upstream with the local mirror and the installed build.
- `fork/update.sh` advances the branch stack and builds it. Use `--no-build` to update the branches alone.
- `fork/build.sh` builds and installs the current fork. `fork/build-mobcam-bridge.sh` builds the pinned bridge, and `fork/install-launcher.sh` installs the launcher kit.

`upstream-main` mirrors upstream master. `mobcam-topic` contains the native source work, and `fork-tools` adds this overview and the maintenance kit.

## Credit and licence

This unofficial, modified fork is based on [Telescope (by LunarKittyy)](https://github.com/LunarKittyy/Telescope) and is licensed under AGPL-3.0. It uses [Mobcam by eerimoq](https://github.com/eerimoq/mobcam) and the Moblin app by eerimoq.

The fork is independent of upstream. The upstream name and artwork belong to LunarKittyy, and remaining upstream artwork is slated for replacement. Report bugs in this repository.
