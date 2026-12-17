# Telescope fork
`upstream-main` mirrors upstream. `mobcam-topic` adds nine commits and is the only branch intended for upstream submission. `fork-tools` adds this directory.
- `fork/status.sh` compares upstream, the local stack, and the installed source.
- `fork/update.sh [--no-build]` advances the stack, then builds unless requested otherwise.
- `fork/build.sh [--now]` builds on the 5950X and installs on the Legion. Quiet hours are 22:00–08:00 on the build host.
Use `fork/install-launcher.sh` to install the launcher kit and `fork/build-mobcam-bridge.sh` for the pinned bridge.
Restore the corresponding `bin/*.prev` binary to roll back. Remove `bin/telescope-rs.sha` when rolling back Telescope so status reports the source as unknown.
Use `PODCAST_CAM_HOME` for a test prefix, then `fork/build.sh --install-from PREFIX` to install the same build.
