<div align="center">

<img src="app_logo.png" width="112" alt="">

# Earshot for Linux

Control your realme, OPPO, and OnePlus earbuds directly from Linux over Bluetooth, without the realme Link or HeyMelody app.

</div>

Earshot talks to your earbuds directly over BlueZ RFCOMM (`AF_BLUETOOTH` + SDP over L2CAP) with a native Rust + GTK4 + WebKitGTK6 desktop app. There is no account, no ads, and no tracking.

## Credits & Why This Exists

This project is a Linux-native port of **[Earshot](https://github.com/samiifound/Earshot)**, originally created by **Sami ([samiifound](https://github.com/samiifound))** for Windows and Android (MIT License). All of the Bluetooth protocol work, 3D earbud models (`models/`), and UI/UX (`ui/web/`) come from the original project.

**Why this fork was made:**
- The original desktop app targets Windows (`win32`/Edge WebView2) and Android.
- This repository brings the exact Earshot UI/UX natively to Linux by replacing the Windows Python backend with a lightweight compiled **Rust + GTK4 + WebKitGTK6** backend (~470 KB binary) that talks directly to BlueZ over D-Bus and `AF_BLUETOOTH` RFCOMM sockets.

## Features

- Battery levels of both earbuds and the charging case, with charging state
- Noise cancelling (Smart, Max, Moderate, Mild), Transparency, and Off
- Wind noise reduction, voice enhancement, volume enhancer, spatial audio, game mode, hi-res audio, in-ear detection, auto answer
- On-buds equalizer presets
- Touch controls customization
- Dual-device connection management
- Find my buds (ring)
- 3D earbud models in their own colours ([105 models](models/README.md))
- Automatic dark/light theme following your desktop

## Requirements

- **BlueZ** (system Bluetooth stack, paired earbuds)
- **Rust** (`cargo`, `rustc`)
- **GTK4**, **libadwaita**, and **WebKitGTK 6.0** development libraries:
  - **Arch / CachyOS**: `sudo pacman -S rust gtk4 libadwaita webkitgtk-6.0`
  - **Ubuntu / Debian**: `sudo apt install cargo libgtk-4-dev libadwaita-1-dev libwebkitgtk-6.0-dev`
  - **Fedora**: `sudo dnf install rust cargo gtk4-devel libadwaita-devel webkitgtk6.0-devel`

## Build & Install

```bash
cargo build --release
./install.sh
```

This builds `target/release/earshot` and installs the standalone app to:
- `~/.local/share/earshot/`
- `~/.local/bin/earshot`
- `~/.local/share/applications/earshot.desktop`

You can then launch **Earshot** from your application menu or by running `earshot`.

## Troubleshooting

- **Stuck on "Looking for your buds":** Check that the earbuds are paired and connected in your Bluetooth settings (`bluetoothctl info <MAC>`), and make sure no other app is holding the RFCOMM control channel.

## Structure

| Path | What it does |
| --- | --- |
| `src/main.rs` | GTK4 + WebKitGTK6 window, `window.pywebview.api` JS bridge, and UI state |
| `src/bluetooth.rs` | BlueZ D-Bus discovery, SDP-over-L2CAP channel lookup, and RFCOMM transport |
| `src/protocol.rs` | OPOv1 Bluetooth frame builder and decoder |
| `src/models.rs` | 3D model catalog loader and `~/.config/earshot` JSON settings |
| `ui/web/` | Web UI and Three.js 3D earbud viewer |
| `models/` | Built-in 3D earbud models |
| `install.sh`, `earshot.desktop` | Desktop launcher and icon installer |
