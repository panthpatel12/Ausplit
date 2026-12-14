// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-yxhbeyk2qpsg

use std::env;

use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "Ausplit";

/// Autostart is only permitted when running a release binary (not from `target\debug`).
pub fn is_autostart_supported(use_mock: bool) -> (bool, &'static str) {
    if use_mock {
        return (false, "Disabled in --mock mode");
    }
    if cfg!(debug_assertions) {
        return (false, "Release build required (debug build)");
    }
    if let Ok(exe) = env::current_exe() {
        let lower = exe.to_string_lossy().to_ascii_lowercase();
        if lower.contains(r"target\debug") || lower.contains("target/debug") {
            return (false, "Release build required");
        }
    }
    (true, "")
}

pub fn set_autostart(enabled: bool, use_mock: bool) -> Result<(), String> {
    if use_mock {
        return Ok(());
    }
    let (supported, reason) = is_autostart_supported(use_mock);
    if enabled && !supported {
        return Err(reason.to_string());
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if enabled {
        let (key, _) = hkcu
            .create_subkey(RUN_KEY_PATH)
            .map_err(|e| format!("Failed to open HKCU Run key: {e}"))?;
        let exe = env::current_exe().map_err(|e| format!("Failed to get exe path: {e}"))?;
        let quoted = format!("\"{}\"", exe.display());
        key.set_value(VALUE_NAME, &quoted)
            .map_err(|e| format!("Failed to write HKCU\\...\\Run\\{VALUE_NAME}: {e}"))?;
    } else if let Ok(key) = hkcu.open_subkey_with_flags(RUN_KEY_PATH, winreg::enums::KEY_SET_VALUE)
    {
        match key.delete_value(VALUE_NAME) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!(
                    "Failed to remove HKCU\\...\\Run\\{VALUE_NAME}: {e}"
                ))
            }
        }
    }
    Ok(())
}
