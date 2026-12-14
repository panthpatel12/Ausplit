# Ausplit

Windows 11 per-application audio routing, volume/mute control, live setup, profiles, and auto-rules.

## Running

- **With the real Windows 11 audio backend**:
  ```powershell
  cargo run
  ```
- **With the mock backend** (no real audio devices required):
  ```powershell
  cargo run -- --mock
  ```
- **Release build** (produces `target\release\Ausplit.exe` with embedded icon & version info, no console window, and enables "Start with Windows"):
  ```powershell
  cargo build --release
  ```

## Build, Lint & Test

```powershell
cargo build
cargo clippy --all-targets -- -D warnings
cargo test
```
