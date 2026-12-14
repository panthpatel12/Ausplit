# Contributing to Ausplit

Thank you for your interest in Ausplit!

## Policy on Pull Requests

Code pull requests are **not accepted at this time**. Ausplit is source-available for personal and noncommercial use under the PolyForm Noncommercial License 1.0.0, and a commercial license may be offered in the future.

**Bug reports, ideas, and feature requests are very welcome** via GitHub Issues!

## Building & Running Locally

Prerequisites: Windows 11, stable Rust toolchain, and Visual Studio C++ Build Tools (MSVC).

```powershell
# Run backend tests
cargo test

# Run desktop tests
cd ausplit-ui
cargo test

# Run the desktop app (mock backend, no audio hardware needed)
cargo run -- --mock
```
