# Ausplit Release Notes

## Backend API Additions & Status

- Added minimal additive methods to `ausplit`:
  - `ProfileManager::remove_profile(&mut self, name: &str) -> bool`
  - `AppState::upsert_profile(&self, profile: Profile) -> Result<()>`
  - `AppState::delete_profile(&self, name: &str) -> Result<bool>`
- All existing backend signatures and behavior remain unchanged.

## Routing Bug Investigation & Fix

1. **Device ordering mismatch**: `Live Setup` previously sorted active devices with the default device first, while `Controller::active_devices` kept unsorted enumeration order, causing dropdown/selection index mismatches. Unified ordering in `ordered_active_devices()` (default first, then stable name/ID order) and switched `Live Setup` to route by explicit `device_id` via `DevicePicker`.
2. **Stale session state after routing**: `route_app` previously mutated `sessions` in memory without re-querying `list_audio_sessions()`. It now refreshes from the backend after every route attempt (reverting selection on failure) and runs a 2-second verification check showing `"Moved. If you still hear it on the old device, pause and play in the app once."` for apps (like Chromium/Brave) that keep their existing audio stream open until pause/play.
3. **Device volume slider**: Removed `alignment: end` around `[VolumeSlider, percent, Mute]` and added `min-width` + `horizontal-stretch: 1` so device sliders expand to fill the row instead of collapsing to a dot.

## Differences from Design PNGs & Implementation Notes

1. **Live Setup (`Live Setup.png`)**: Matches the PNG layout (header + `"Save as profile"`, help line, `"APPS: TAP A DEVICE TO MOVE THE APP"` rows with app name, dynamic 1–3 device buttons + `"+N"` overflow dropdown, volume slider + percent + Mute, and `"DEVICE VOLUME"` card with name, badge, slider, percent, and Mute).
2. **Profiles (`Profiles.png`)**: Added an explicit `Rename` button next to the selected profile title and a `×` remove-row button on each row so renaming and row deletion are discoverable without hidden gestures.
3. **Settings (`Settings.png`)**: Added `Reset all apps to default`, `Restore device volumes`, and `Restore audio settings on exit` toggle, plus a status note under `Start with Windows` when running a debug or `--mock` build.
4. **Tray Mini-Mixer (`Tray mini-mixer.png`)**: Uses a standard always-on-top `360x480` window frame and closes on `Esc` or the window close button. Focus-loss auto-hide was skipped because Slint 1.19 does not expose a cross-platform focus-lost callback without raw Win32 window-procedure hooks.
5. **Single-Instance Guard**: Uses `single-instance` (Windows named mutex `AusplitSingleInstanceMutex`) and `windows-sys` (`FindWindowW` / `ShowWindow(SW_RESTORE)` / `SetForegroundWindow`). Skipped in `--mock` mode so mock and real runs can coexist; if mutex creation fails, logs a warning and continues.

## Not Tested on Real Hardware

- Physical Bluetooth device disconnect/reconnect and live `brave.exe` / `chrome.exe` audio stream switching (only `System Sounds` was active during CLI verification; Bluetooth devices were `Unplugged`, and `brave.exe` was not playing audio).
- Interactive GUI clicking, slider dragging (device & app), 1 Hz external Windows volume sync, tray icon clicks, and global hotkey presses (`Ctrl + Alt + M`, `Ctrl + Alt + P`).
- Release-mode `Start with Windows` registry write (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Ausplit`).

## Files Written & Registry Keys Created

### Files
- `%APPDATA%\Ausplit\config.json` — profiles and auto-rules (managed by `ausplit`).
- `%APPDATA%\Ausplit\ui-settings.json` — UI settings (accent, toggles, hotkeys), written atomically via `ui-settings.json.tmp` -> `ui-settings.json`.
- `%APPDATA%\Ausplit\ui-settings.json.bak` — created automatically if `ui-settings.json` is found to be corrupt JSON.
- `%TEMP%\ausplit-mock-config.json` & `%TEMP%\ausplit-mock-ui-settings.json` — used only when running with `--mock`.

### Registry
- `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Ausplit` — created only when **Start with Windows** is enabled in a release build; deleted when toggled off.

### How to Remove All Data
```powershell
Remove-Item -Path "$env:APPDATA\Ausplit" -Recurse -Force -ErrorAction SilentlyContinue
reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v Ausplit /f
```
