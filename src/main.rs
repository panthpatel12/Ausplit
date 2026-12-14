// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-q3hu4wh4kyce

use std::env;
use std::process;
use std::sync::Arc;

use ausplit::audio::windows::WindowsAudioBackend;
use ausplit::{match_device_by_name, normalize_process_name, AppState, AppTarget, AudioBackend};

fn print_usage() {
    eprintln!(
        "Ausplit CLI test harness\n\
         Usage:\n\
         \tcargo run -- devices\n\
         \tcargo run -- sessions\n\
         \tcargo run -- route <process> <device-name>\n\
         \tcargo run -- reset <process>\n\
         \tcargo run -- volume <process> <0-100>\n\
         \tcargo run -- mute <process> [on|off]\n\
         \tcargo run -- watch\n\
         \tcargo run -- profile list\n\
         \tcargo run -- profile apply <name>\n\
         \tcargo run -- profile save <name>"
    );
}

fn parse_target(arg: &str) -> AppTarget {
    if let Ok(pid) = arg.parse::<u32>() {
        AppTarget::Pid(pid)
    } else {
        AppTarget::ProcessName(arg.to_string())
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        print_usage();
        process::exit(1);
    };

    let backend = match WindowsAudioBackend::new() {
        Ok(b) => b,
        Err(e) => {
            eprintln!("Failed to initialize Windows audio backend: {e}");
            process::exit(1);
        }
    };

    match cmd {
        "devices" => match backend.list_output_devices() {
            Ok(devices) => {
                println!("Output devices ({}):", devices.len());
                for d in devices {
                    let def = if d.is_default { " [DEFAULT]" } else { "" };
                    println!(
                        "  - {} | {:?} | {:?}{}\n    id: {}",
                        d.name, d.state, d.connection_type, def, d.id
                    );
                }
            }
            Err(e) => {
                eprintln!("Error listing devices: {e}");
                process::exit(1);
            }
        },
        "sessions" => match backend.list_audio_sessions() {
            Ok(sessions) => {
                println!("Audio sessions ({}):", sessions.len());
                for s in sessions {
                    println!(
                        "  - {} (pid: {}) | active: {} | vol: {:.0}% | muted: {}\n    display: {}\n    exe: {}\n    device: {}\n    session: {}",
                        s.process_name,
                        s.pid,
                        s.is_active,
                        s.volume * 100.0,
                        s.muted,
                        s.display_name,
                        s.exe_path.as_deref().unwrap_or("<none>"),
                        s.device_id,
                        s.session_id
                    );
                }
            }
            Err(e) => {
                eprintln!("Error listing sessions: {e}");
                process::exit(1);
            }
        },
        "route" => {
            if args.len() < 3 {
                eprintln!("Usage: route <process> <device-name>");
                process::exit(1);
            }
            let target = parse_target(&args[1]);
            let device_query = args[2..].join(" ");
            let devices = match backend.list_output_devices() {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("Error listing devices: {e}");
                    process::exit(1);
                }
            };
            let Some(device) = match_device_by_name(&devices, &device_query) else {
                eprintln!("No output device matching '{device_query}'");
                process::exit(1);
            };
            match backend.set_app_output_device(&target, &device.id) {
                Ok(()) => println!("Routed {:?} -> {} ({})", target, device.name, device.id),
                Err(e) => {
                    eprintln!("Error routing {:?}: {e}", target);
                    process::exit(1);
                }
            }
        }
        "reset" => {
            if args.len() < 2 {
                eprintln!("Usage: reset <process>");
                process::exit(1);
            }
            let target = parse_target(&args[1]);
            match backend.reset_app_to_default(&target) {
                Ok(()) => println!("Reset {:?} to system default", target),
                Err(e) => {
                    eprintln!("Error resetting {:?}: {e}", target);
                    process::exit(1);
                }
            }
        }
        "volume" => {
            if args.len() < 3 {
                eprintln!("Usage: volume <process> <0-100>");
                process::exit(1);
            }
            let target = parse_target(&args[1]);
            let pct: f32 = match args[2].parse() {
                Ok(v) if (0.0..=100.0).contains(&v) => v,
                _ => {
                    eprintln!("Volume must be a number between 0 and 100");
                    process::exit(1);
                }
            };
            match backend.set_app_volume(&target, pct / 100.0) {
                Ok(()) => {
                    let peak = backend.get_app_peak_level(&target).unwrap_or(0.0);
                    println!(
                        "Set {:?} volume to {:.0}% (current peak: {:.3})",
                        target, pct, peak
                    );
                }
                Err(e) => {
                    eprintln!("Error setting volume for {:?}: {e}", target);
                    process::exit(1);
                }
            }
        }
        "mute" => {
            if args.len() < 2 {
                eprintln!("Usage: mute <process> [on|off]");
                process::exit(1);
            }
            let target = parse_target(&args[1]);
            let muted = if args.len() >= 3 {
                match args[2].to_ascii_lowercase().as_str() {
                    "on" | "true" | "1" => true,
                    "off" | "false" | "0" => false,
                    other => {
                        eprintln!("Invalid mute state '{other}', expected on|off");
                        process::exit(1);
                    }
                }
            } else {
                let sessions = backend.list_audio_sessions().unwrap_or_default();
                let currently_muted = sessions
                    .iter()
                    .find(|s| match &target {
                        AppTarget::Pid(p) => s.pid == *p,
                        AppTarget::ProcessName(n) => {
                            normalize_process_name(&s.process_name) == normalize_process_name(n)
                        }
                    })
                    .map(|s| s.muted)
                    .unwrap_or(false);
                !currently_muted
            };
            match backend.set_app_mute(&target, muted) {
                Ok(()) => println!("Set {:?} mute = {}", target, muted),
                Err(e) => {
                    eprintln!("Error setting mute for {:?}: {e}", target);
                    process::exit(1);
                }
            }
        }
        "watch" => {
            let rx = match backend.subscribe() {
                Ok(rx) => rx,
                Err(e) => {
                    eprintln!("Error subscribing to audio events: {e}");
                    process::exit(1);
                }
            };
            println!("Watching for live audio events (Ctrl+C to stop)...");
            while let Ok(event) = rx.recv() {
                println!("[EVENT] {:?}", event);
            }
        }
        "profile" => {
            if args.len() < 2 {
                eprintln!("Usage: profile <list|apply <name>|save <name>>");
                process::exit(1);
            }
            let state = match AppState::new(Arc::new(backend)) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Error initializing AppState: {e}");
                    process::exit(1);
                }
            };
            match args[1].as_str() {
                "list" => match state.list_profiles() {
                    Ok(profiles) => {
                        println!("Profiles ({}):", profiles.len());
                        for p in profiles {
                            println!("  - {} ({} entries)", p.name, p.entries.len());
                        }
                    }
                    Err(e) => {
                        eprintln!("Error listing profiles: {e}");
                        process::exit(1);
                    }
                },
                "apply" => {
                    if args.len() < 3 {
                        eprintln!("Usage: profile apply <name>");
                        process::exit(1);
                    }
                    let name = &args[2];
                    match state.apply_profile(name) {
                        Ok(()) => println!("Applied profile '{name}'"),
                        Err(e) => {
                            eprintln!("Error applying profile '{name}': {e}");
                            process::exit(1);
                        }
                    }
                }
                "save" => {
                    if args.len() < 3 {
                        eprintln!("Usage: profile save <name>");
                        process::exit(1);
                    }
                    let name = &args[2];
                    match state.capture_current_as_profile(name) {
                        Ok(p) => println!(
                            "Saved profile '{}' ({} captured entries)",
                            p.name,
                            p.entries.len()
                        ),
                        Err(e) => {
                            eprintln!("Error saving profile '{name}': {e}");
                            process::exit(1);
                        }
                    }
                }
                other => {
                    eprintln!("Unknown profile subcommand: {other}");
                    process::exit(1);
                }
            }
        }
        _ => {
            eprintln!("Unknown command: {cmd}");
            print_usage();
            process::exit(1);
        }
    }
}
