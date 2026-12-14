<p align="center">
  <img src="docs/logo.png" alt="Ausplit logo" width="128" />
</p>

<h1 align="center">Ausplit</h1>

<p align="center">
  Route every app's audio to the device you choose, on Windows 11.
</p>

<p align="center">
  Created by <a href="https://github.com/panthpatel12">Panth Patel</a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-11-0078D6?logo=windows&logoColor=white" alt="Windows 11" />
  <img src="https://img.shields.io/badge/Built%20with-Rust-orange?logo=rust" alt="Built with Rust" />
  <img src="https://img.shields.io/badge/License-PolyForm%20Noncommercial%201.0.0-blue" alt="PolyForm Noncommercial 1.0.0" />
  <a href="https://github.com/panthpatel12/Ausplit/releases"><img src="https://img.shields.io/github/v/release/panthpatel12/Ausplit" alt="Latest Release" /></a>
  <a href="https://slint.dev"><img src="https://img.shields.io/badge/Made%20with-Slint-2379F4" alt="Made with Slint" /></a>
</p>

---

## Why Ausplit?

Play music on a Bluetooth speaker while your game and voice chat stay on wired headphones — without digging through Windows Settings. Ausplit gives gamers and streamers one-click per-app audio routing, per-app and per-device volume controls, saved profiles, automatic routing rules that survive Bluetooth reconnects, and live level meters.

## Screenshots

| Live Setup | Mixer |
| --- | --- |
| ![Live Setup](docs/screenshots/live-setup.png) | ![Mixer](docs/screenshots/mixer.png) |

| Devices | Profiles |
| --- | --- |
| ![Devices](docs/screenshots/devices.png) | ![Profiles](docs/screenshots/profiles.png) |

| Auto-Rules | Settings |
| --- | --- |
| ![Auto-Rules](docs/screenshots/auto-rules.png) | ![Settings](docs/screenshots/settings.png) |

## Features

- **Live Setup**: Tap a device button on any running app to move it immediately, with a `+N` overflow menu when more than 3 active devices are connected, plus per-device master volume sliders.
- **Mixer**: One card per application (grouping multi-session browsers like Chrome and Brave), volume slider, mute toggle, output device dropdown, 20 Hz smoothed level meters, profile switcher, and search filter.
- **Devices**: View all output devices with Bluetooth / Wired / Virtual / Default badges, connection state, which apps are using each device, and master volume/mute controls on active devices.
- **Profiles**: Create, edit, rename, duplicate, delete, capture, and apply named presets (`Gaming`, `Streaming`, `Chill`). Devices are matched by name so profiles keep working after Bluetooth reconnects.
- **Auto-Rules**: Automatically route an app to a chosen device when it starts playing audio or when its target device reconnects.
- **System Tray & Mini-Mixer**: Compact `360x480` tray popup with quick app controls and profile switching, plus global hotkeys (`Ctrl + Alt + M` to mute music, `Ctrl + Alt + P` for next profile).
- **Restore on Exit**: Optionally restores modified app routes, app volumes/mutes, and device volumes when Ausplit exits.

## Download and Install

1. Go to the [Releases page](https://github.com/panthpatel12/Ausplit/releases).
2. Download `Ausplit-v1.0.0-windows-x64.zip` and `Ausplit-v1.0.0-windows-x64.zip.sha256`.
3. Verify the SHA-256 checksum in PowerShell:
   ```powershell
   Get-FileHash .\Ausplit-v1.0.0-windows-x64.zip -Algorithm SHA256
   Get-Content .\Ausplit-v1.0.0-windows-x64.zip.sha256
   ```
4. Extract the zip and run `Ausplit.exe` (no installer required).

> **Windows SmartScreen Note**: Because `Ausplit.exe` is not code-signed yet, Windows SmartScreen may show *"Windows protected your PC"*. Click **More info** and then **Run anyway** after verifying the SHA-256 checksum.

## Quick Start Guide

- **Live Setup**: Shows every app currently producing audio. Tap a device button (`Headphones`, `Speakers`, `Bluetooth Speaker`, etc.) to move that app right away. If more than 3 active devices exist, click `+N` to pick from the rest. Use **Device volume** below to adjust each device's master volume. Click **Save as profile** to snapshot the current setup.
- **Mixer**: Adjust individual app volumes, mute/unmute, switch output devices, watch live level meters, filter by name, or apply a saved profile.
- **Devices**: Inspect all Windows playback endpoints, see which apps are routed to each one, and adjust master volume/mute on active devices.
- **Profiles**: Manage presets on the left and edit per-app device/volume/mute rows on the right.
- **Auto-Rules**: Add rules like `chrome.exe -> Bluetooth Speaker`. Rules apply on startup, when an app starts audio, and when a device reconnects.
- **Settings**: Toggle **Start with Windows** (release builds only), **Minimize to tray on close**, **Show level meters**, **Restore audio settings on exit**, pick an accent color, customize global hotkeys, or reset all apps / restore device volumes.
- **Tray & Mini-Mixer**: Left-click the tray icon to toggle the compact mini-mixer (`Esc` closes it); right-click for **Open Ausplit** and **Quit**.

## Streamers and Content Creators

Panth Patel, the licensor, additionally permits individuals to use Ausplit while streaming, recording or publishing content, even if that content earns money, as long as they do not sell, rent or bundle Ausplit itself or use it as part of a paid product or service. These additional permissions apply to the versions released while [ADDITIONAL-PERMISSIONS.md](ADDITIONAL-PERMISSIONS.md) says so. They may be changed for future versions. All other commercial use needs written permission.

## How It Works

Ausplit is written in Rust and uses Windows Core Audio (**WASAPI**) via the official `windows` crate for device enumeration, session discovery, volume/mute control, peak metering, and live notifications (`IMMNotificationClient`, `IAudioSessionNotification`, `IAudioSessionEvents`).

Because Windows has no public SDK API for per-app output device switching, Ausplit uses the same internal WinRT/COM interface that Windows Settings uses (`Windows.Media.Internal.AudioPolicyConfig` / `IAudioPolicyConfigFactory`). If a future Windows update changes or removes this internal interface, Ausplit reports **Routing unavailable** in Diagnostics while devices, volume/mute, meters, and live events continue to work.

The desktop interface is built with **Slint** and communicates with the backend exclusively through the platform-agnostic `AudioBackend` trait and `AppState` coordinator.

## Settings Storage & Uninstalling

- **Config & UI settings**: Stored in `%APPDATA%\Ausplit\` (`config.json` for profiles and auto-rules; `ui-settings.json` for theme, toggles, and hotkeys).
- **Restore audio settings on exit**: When enabled (default), Ausplit snapshots an app's volume/mute and a device's volume/mute the first time you change them, and resets per-app routes to the system default + restores those snapshots when you quit Ausplit. Minimizing to the tray does not trigger a restore.
- **Uninstall completely**:
  1. Turn off **Start with Windows** in Settings (removes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Ausplit`).
  2. Right-click the tray icon and click **Quit**.
  3. Delete `Ausplit.exe` and delete `%APPDATA%\Ausplit\`.

## Troubleshooting & FAQ

- **An app stays on the old device after I click another device**: Chromium browsers (Brave, Chrome, Edge) and some games keep their active audio stream open until playback restarts. Pause and play once in the app.
- **Audio is stuck on the wrong device after closing**: Click **Reset all apps to default** in Settings, or reset the app in Windows Settings > System > Sound > Volume mixer.
- **Bluetooth device is missing**: Make sure it is connected and enabled in Windows Sound settings. Once connected, Ausplit detects it automatically and reapplies matching auto-rules.
- **No sound**: Check whether the app or its target device is muted in **Live Setup** or **Devices**.
- **Hotkey conflict**: If `Ctrl + Alt + M` or `Ctrl + Alt + P` is already used by another app, Ausplit shows a warning toast and keeps running; change the hotkey in **Settings**.
- **Launching Ausplit a second time does nothing**: Ausplit uses a single-instance guard; a second launch restores and focuses the already-running window.

## Known Limitations

- **Windows 11 only** (tested on Windows 11 Build 26300); macOS is not supported yet.
- Per-app routing depends on an undocumented Windows internal API.
- `Ausplit.exe` is not code-signed.
- Focus-loss auto-hide on the tray mini-mixer is not implemented (close with `Esc` or the window close button).

## Build from Source

### Prerequisites
- Windows 11
- Stable Rust toolchain (`rustup`)
- Visual Studio C++ Build Tools (MSVC)

### Commands
```powershell
# Run desktop app with real Windows audio backend
cd ausplit-ui
cargo run

# Run desktop app with mock backend (no audio hardware needed)
cargo run -- --mock

# Run unit tests (backend and desktop)
cargo test
cd ..
cargo test

# Build release Ausplit.exe (outputs to ausplit-ui\target\release\Ausplit.exe)
cd ausplit-ui
cargo build --release
```

### Backend CLI Commands (from repository root)
```powershell
cargo run -- devices
cargo run -- sessions
cargo run -- route chrome "Bluetooth Speaker"
cargo run -- reset chrome
cargo run -- volume chrome 65
cargo run -- mute chrome on
cargo run -- watch
cargo run -- profile list
cargo run -- profile save Gaming
cargo run -- profile apply Gaming
```

### Repository Structure
```text
Ausplit/
├── Cargo.toml                  # ausplit backend crate
├── src/                        # WASAPI backend, routing, profiles, rules, CLI
├── ausplit-ui/                 # Slint desktop application (Ausplit.exe)
│   ├── Cargo.toml
│   ├── build.rs                # Slint compile + Windows icon/version resource
│   ├── assets/                 # icon.ico, icon.png
│   ├── ui/                     # Slint theme, components, and 6 pages
│   └── src/                    # controller, events, tray, hotkeys, autostart, mock
├── docs/                       # logo and screenshot placeholders
├── scripts/                    # provenance helper script
├── LICENSE                     # PolyForm Noncommercial License 1.0.0
├── ADDITIONAL-PERMISSIONS.md   # Streamer/content creator permissions
├── THIRD-PARTY-NOTICES.md
└── NOTICE
```

## Roadmap

- Multi-device live testing & automated UI integration tests
- Code signing for Windows SmartScreen
- Per-app audio capture / input routing support
- macOS CoreAudio backend implementing `AudioBackend`

## License

Ausplit is **source-available, free for personal and noncommercial use** under the [PolyForm Noncommercial License 1.0.0](LICENSE) with the copyright notice kept intact.

Commercial use (selling Ausplit, using it in a business, or bundling it in a paid product) requires written permission from **Panth Patel**. For commercial licensing, contact `panthaptel3067@gmail.com`.

See [LICENSE](LICENSE) and [ADDITIONAL-PERMISSIONS.md](ADDITIONAL-PERMISSIONS.md) for full terms.

**The name Ausplit and the Ausplit logo are not licensed for use by others.**

## Credits & Disclaimer

- Inspired by [EarTrumpet](https://github.com/File-New-Project/EarTrumpet) (MIT) for per-app Windows audio routing research; see [NOTICE](NOTICE).
- Built with [Slint](https://slint.dev) under the Slint Royalty-free Desktop, Mobile and Web Applications License.
- Not affiliated with Microsoft. Windows is a trademark of Microsoft Corporation.
