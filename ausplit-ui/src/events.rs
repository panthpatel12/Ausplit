// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-jfmm8t6w2emu

use std::collections::HashMap;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ausplit::AudioEvent;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

use crate::controller::WorkerCommand;

pub struct EventBridge {
    stop_tx: Sender<()>,
    handle: Option<JoinHandle<()>>,
}

impl EventBridge {
    pub fn start(rx: Receiver<AudioEvent>, cmd_tx: Sender<WorkerCommand>) -> Self {
        let (stop_tx, stop_rx) = crossbeam_channel::bounded::<()>(1);

        let handle = thread::Builder::new()
            .name("ausplit-event-bridge".into())
            .spawn(move || {
                loop {
                    if stop_rx.try_recv().is_ok() {
                        break;
                    }

                    match rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(first) => {
                            // Coalesce bursty VolumeChanged events in a short drain.
                            let mut structural_refresh = false;
                            let mut vol_updates: HashMap<(String, u32), (f32, bool)> =
                                HashMap::new();

                            let mut process_one = |ev: AudioEvent| match ev {
                                AudioEvent::VolumeChanged {
                                    session_id,
                                    pid,
                                    volume,
                                    muted,
                                } => {
                                    vol_updates.insert((session_id, pid), (volume, muted));
                                }
                                AudioEvent::DeviceAdded(_)
                                | AudioEvent::DeviceRemoved(_)
                                | AudioEvent::DefaultChanged(_)
                                | AudioEvent::SessionStarted(_)
                                | AudioEvent::SessionEnded { .. } => {
                                    structural_refresh = true;
                                }
                            };

                            process_one(first);
                            while let Ok(next) = rx.try_recv() {
                                process_one(next);
                            }

                            if structural_refresh {
                                let _ = cmd_tx.send(WorkerCommand::RefreshAll);
                            } else if !vol_updates.is_empty() {
                                let batch: Vec<AudioEvent> = vol_updates
                                    .into_iter()
                                    .map(|((session_id, pid), (volume, muted))| {
                                        AudioEvent::VolumeChanged {
                                            session_id,
                                            pid,
                                            volume,
                                            muted,
                                        }
                                    })
                                    .collect();
                                let _ = cmd_tx.send(WorkerCommand::VolumeEventsCoalesced(batch));
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .ok();

        Self { stop_tx, handle }
    }

    pub fn stop(&mut self) {
        let _ = self.stop_tx.send(());
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for EventBridge {
    fn drop(&mut self) {
        self.stop();
    }
}
