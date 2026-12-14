// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-tcuq697zq53e

use thiserror::Error;

pub type Result<T> = std::result::Result<T, AusplitError>;

#[derive(Debug, Error)]
pub enum AusplitError {
    #[error("audio subsystem initialization failed: {0}")]
    AudioInit(String),

    #[error("Windows COM/WinRT error: {0}")]
    ComError(String),

    #[error("audio device not found: {0}")]
    DeviceNotFound(String),

    #[error("audio session not found for target: {0}")]
    SessionNotFound(String),

    #[error("per-app routing interface is unavailable: {0}")]
    RoutingUnavailable(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("configuration I/O error: {0}")]
    ConfigIo(String),

    #[error("profile not found: {0}")]
    ProfileNotFound(String),

    #[error("event channel closed")]
    ChannelClosed,
}
