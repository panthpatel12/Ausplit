# Changelog

All notable changes to Ausplit are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.0] - 2026-12-14

### Added
- **Per-Application Audio Routing**: Route individual running applications (including multi-session browsers) to any active Windows 11 output device and reset back to the system default.
- **Live Setup Page**: One-click device buttons per app (with `+N` overflow dropdown when more than 3 active devices are connected), per-app volume/mute, and per-device master volume/mute controls.
- **Mixer Page**: Per-app cards grouped by process with volume sliders, mute toggles, active output device dropdowns, real-time 20 Hz smoothed peak level meters, search filter, and profile switching.
- **Devices Page**: Live list of output devices with Bluetooth/Wired/Virtual/Default badges, active/unplugged/not-present state, connected apps summary, and master volume/mute controls on active devices.
- **Profiles & Auto-Rules**: Create, edit, rename, duplicate, delete, capture, and apply named routing/volume profiles (`Gaming`, `Streaming`, `Chill` presets), plus automatic routing rules that match devices by name across Bluetooth reconnects.
- **System Tray, Mini-Mixer & Hotkeys**: System tray icon with compact 360x480 mini-mixer window, right-click menu (`Open Ausplit`, `Quit`), global hotkeys (`Ctrl + Alt + M`, `Ctrl + Alt + P`), optional Start with Windows (release builds), single-instance guard, and automatic restore-on-exit for modified apps and devices.
- **Release Packaging**: `Ausplit.exe` with embedded multi-size icon, Windows version metadata, and `ausplit-ui/build-release.ps1`.
