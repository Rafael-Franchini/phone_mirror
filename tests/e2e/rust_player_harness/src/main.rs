use std::net::IpAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use phone_mirror_adb::{build_pair_args, StreamAuthSession};
use phone_mirror_player::{
    build_scrcpy_args, friendly_error, is_valid_companion_pin, lock_resilient, parse_ip_port,
    resolve_scrcpy_path_with, should_accept_stop_packet, should_trigger_reconnect,
    AutoReconnectState, Profile, ReconnectFailureOutcome, ReconnectTarget, ScrcpyLaunchConfig,
    VideoCodec, SCRCPY_NOT_FOUND_MSG,
};

fn take_opt(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    if *i + 1 >= args.len() {
        return Err(format!("Missing value for {flag}"));
    }
    *i += 1;
    Ok(args[*i].clone())
}

fn parse_bool(s: &str) -> Result<bool, String> {
    match s.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(format!("Invalid boolean: {s}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: rust_player_harness <subcommand> [args...]");
        return ExitCode::from(1);
    }

    match args[1].as_str() {
        "resolve-scrcpy" => {
            let mut exe_dir: Option<PathBuf> = None;
            let mut env_scrcpy: Option<PathBuf> = None;
            let mut winget_root: Option<PathBuf> = None;
            let mut path_dirs: Vec<PathBuf> = Vec::new();

            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--exe-dir" => match take_opt(&args, &mut i, "--exe-dir") {
                        Ok(v) => exe_dir = Some(PathBuf::from(v)),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--env-scrcpy" => match take_opt(&args, &mut i, "--env-scrcpy") {
                        Ok(v) => env_scrcpy = Some(PathBuf::from(v)),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--winget-root" => match take_opt(&args, &mut i, "--winget-root") {
                        Ok(v) => winget_root = Some(PathBuf::from(v)),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--path-dir" => match take_opt(&args, &mut i, "--path-dir") {
                        Ok(v) => path_dirs.push(PathBuf::from(v)),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    other => {
                        eprintln!("Unknown flag: {other}");
                        return ExitCode::from(1);
                    }
                }
                i += 1;
            }

            match resolve_scrcpy_path_with(
                exe_dir.as_deref(),
                env_scrcpy.as_deref(),
                winget_root.as_deref(),
                &path_dirs,
            ) {
                Ok(p) => {
                    println!("PATH={}", p.display());
                    ExitCode::SUCCESS
                }
                Err(_) => {
                    println!("ERR:NOT_FOUND");
                    ExitCode::from(2)
                }
            }
        }

        "missing-scrcpy-msg" => {
            println!("MSG={SCRCPY_NOT_FOUND_MSG}");
            ExitCode::SUCCESS
        }

        "build-scrcpy-args" => {
            let mut serial: Option<String> = None;
            let mut profile_str: Option<String> = None;
            let mut codec_str: Option<String> = None;
            let mut audio: Option<bool> = None;
            let mut screen_off: Option<bool> = None;
            let mut record_enabled: Option<bool> = None;
            let mut record_path: Option<PathBuf> = None;

            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--serial" => match take_opt(&args, &mut i, "--serial") {
                        Ok(v) => serial = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--profile" => match take_opt(&args, &mut i, "--profile") {
                        Ok(v) => profile_str = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--codec" => match take_opt(&args, &mut i, "--codec") {
                        Ok(v) => codec_str = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--audio" => match take_opt(&args, &mut i, "--audio") {
                        Ok(v) => match parse_bool(&v) {
                            Ok(b) => audio = Some(b),
                            Err(e) => {
                                eprintln!("{e}");
                                return ExitCode::from(1);
                            }
                        },
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--screen-off" => match take_opt(&args, &mut i, "--screen-off") {
                        Ok(v) => match parse_bool(&v) {
                            Ok(b) => screen_off = Some(b),
                            Err(e) => {
                                eprintln!("{e}");
                                return ExitCode::from(1);
                            }
                        },
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--record-enabled" => match take_opt(&args, &mut i, "--record-enabled") {
                        Ok(v) => match parse_bool(&v) {
                            Ok(b) => record_enabled = Some(b),
                            Err(e) => {
                                eprintln!("{e}");
                                return ExitCode::from(1);
                            }
                        },
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--record" => match take_opt(&args, &mut i, "--record") {
                        Ok(v) => record_path = Some(PathBuf::from(v)),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    other => {
                        eprintln!("Unknown flag: {other}");
                        return ExitCode::from(1);
                    }
                }
                i += 1;
            }

            let (Some(ser), Some(prof_s), Some(cod_s), Some(aud), Some(soff)) =
                (serial, profile_str, codec_str, audio, screen_off)
            else {
                eprintln!("Missing required flags for build-scrcpy-args");
                return ExitCode::from(1);
            };

            let profile = match prof_s.to_ascii_lowercase().as_str() {
                "competitivo" => Profile::Competitivo,
                "produtividade" => Profile::Produtividade,
                "economia" => Profile::Economia,
                other => {
                    eprintln!("Unknown profile: {other}");
                    return ExitCode::from(1);
                }
            };

            let codec = match cod_s.to_ascii_lowercase().as_str() {
                "h264" => VideoCodec::H264,
                "h265" => VideoCodec::H265,
                "av1" => VideoCodec::Av1,
                other => {
                    eprintln!("Unknown codec: {other}");
                    return ExitCode::from(1);
                }
            };

            let rec_on = record_enabled.unwrap_or(record_path.is_some());
            let cfg = ScrcpyLaunchConfig {
                serial: ser,
                profile,
                codec,
                screen_off: soff,
                audio_enabled: aud,
                record_enabled: rec_on,
                record_path,
            };

            match build_scrcpy_args(&cfg) {
                Ok(built) => {
                    for a in built {
                        println!("ARG:{a}");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    println!("ERR:INVALID:{e}");
                    ExitCode::from(2)
                }
            }
        }

        "friendly-error" => {
            let mut lines: Vec<String> = Vec::new();
            let mut empty = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--line" => match take_opt(&args, &mut i, "--line") {
                        Ok(v) => lines.push(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--empty" => empty = true,
                    other => {
                        eprintln!("Unknown flag: {other}");
                        return ExitCode::from(1);
                    }
                }
                i += 1;
            }
            if empty {
                lines.clear();
            }
            println!("MSG:{}", friendly_error(&lines));
            ExitCode::SUCCESS
        }

        "mutex-poison" => {
            let mut panics: usize = 1;
            let mut lines: usize = 0;
            let mut error_tail: Option<String> = None;

            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--panics" => match take_opt(&args, &mut i, "--panics") {
                        Ok(v) => match v.parse::<usize>() {
                            Ok(n) => panics = n,
                            Err(_) => {
                                eprintln!("Invalid --panics");
                                return ExitCode::from(1);
                            }
                        },
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--lines" => match take_opt(&args, &mut i, "--lines") {
                        Ok(v) => match v.parse::<usize>() {
                            Ok(n) => lines = n,
                            Err(_) => {
                                eprintln!("Invalid --lines");
                                return ExitCode::from(1);
                            }
                        },
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--error-tail" => match take_opt(&args, &mut i, "--error-tail") {
                        Ok(v) => error_tail = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    other => {
                        eprintln!("Unknown flag: {other}");
                        return ExitCode::from(1);
                    }
                }
                i += 1;
            }

            let log = Arc::new(Mutex::new(Vec::<String>::new()));
            {
                let mut g = lock_resilient(&log);
                for idx in 0..lines {
                    g.push(format!("INFO: line {idx}"));
                }
            }

            for p in 0..panics {
                let cloned = Arc::clone(&log);
                let tail = if p + 1 == panics {
                    error_tail.clone()
                } else {
                    None
                };
                let handle = std::thread::spawn(move || {
                    let mut g = lock_resilient(&cloned);
                    if let Some(t) = tail {
                        g.push(t);
                    } else {
                        g.push(format!("PANIC_LINE_{p}"));
                    }
                    panic!("intentional test poison #{p}");
                });
                let _ = handle.join();
            }

            let snapshot = {
                let g = lock_resilient(&log);
                g.clone()
            };
            println!("COUNT={}", snapshot.len());
            println!("MSG={}", friendly_error(&snapshot));
            ExitCode::SUCCESS
        }

        "validate-pair" => {
            let mut ip_port: Option<String> = None;
            let mut code: Option<String> = None;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--ip-port" => match take_opt(&args, &mut i, "--ip-port") {
                        Ok(v) => ip_port = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--code" => match take_opt(&args, &mut i, "--code") {
                        Ok(v) => code = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    other => {
                        eprintln!("Unknown flag: {other}");
                        return ExitCode::from(1);
                    }
                }
                i += 1;
            }
            let (Some(addr), Some(c)) = (ip_port, code) else {
                eprintln!("Missing --ip-port or --code");
                return ExitCode::from(1);
            };
            let (host, port) = match parse_ip_port(&addr) {
                Ok(hp) => hp,
                Err(msg) => {
                    println!("ERR:INVALID:{msg}");
                    return ExitCode::from(2);
                }
            };
            let trimmed_code = c.trim();
            if trimmed_code.len() != 6 || !trimmed_code.bytes().all(|b| b.is_ascii_digit()) {
                println!("ERR:INVALID:Pairing code must be 6 digits");
                return ExitCode::from(2);
            }
            match build_pair_args(&format!("{host}:{port}"), trimmed_code) {
                Ok(pair_args) => {
                    println!("OK|{}|{}", pair_args[1], pair_args[2]);
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    println!("ERR:INVALID:{e}");
                    ExitCode::from(2)
                }
            }
        }

        "validate-pin" => {
            let mut pin: Option<String> = None;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--pin" => match take_opt(&args, &mut i, "--pin") {
                        Ok(v) => pin = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    other => {
                        eprintln!("Unknown flag: {other}");
                        return ExitCode::from(1);
                    }
                }
                i += 1;
            }
            let Some(p) = pin else {
                eprintln!("Missing --pin");
                return ExitCode::from(1);
            };
            if is_valid_companion_pin(&p) {
                println!("PIN={}", p.trim());
                ExitCode::SUCCESS
            } else {
                println!("ERR:INVALID:Companion PIN must be 6 digits");
                ExitCode::from(2)
            }
        }

        "verify-stop" => {
            let mut packet: Option<String> = None;
            let mut src_ip: Option<IpAddr> = None;
            let mut target_ip: Option<String> = None;
            let mut pin: Option<String> = None;
            let mut token: Option<String> = None;

            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--packet" => match take_opt(&args, &mut i, "--packet") {
                        Ok(v) => packet = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--src-ip" => match take_opt(&args, &mut i, "--src-ip") {
                        Ok(v) => match v.parse::<IpAddr>() {
                            Ok(ip) => src_ip = Some(ip),
                            Err(_) => {
                                eprintln!("Invalid --src-ip");
                                return ExitCode::from(1);
                            }
                        },
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--target-ip" => match take_opt(&args, &mut i, "--target-ip") {
                        Ok(v) => target_ip = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--pin" => match take_opt(&args, &mut i, "--pin") {
                        Ok(v) => pin = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--token" => match take_opt(&args, &mut i, "--token") {
                        Ok(v) => token = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    other => {
                        eprintln!("Unknown flag: {other}");
                        return ExitCode::from(1);
                    }
                }
                i += 1;
            }

            let (Some(pkt), Some(src)) = (packet, src_ip) else {
                eprintln!("Missing --packet or --src-ip");
                return ExitCode::from(1);
            };

            let session = match (target_ip, pin, token) {
                (Some(t), Some(p), Some(tok)) => Some(StreamAuthSession {
                    target_ip: t,
                    pin: p,
                    session_token: tok,
                }),
                (None, None, None) => None,
                _ => {
                    eprintln!("Provide all of --target-ip, --pin, --token or none");
                    return ExitCode::from(1);
                }
            };

            let accepted = should_accept_stop_packet(&pkt, src, session.as_ref());
            println!("ACCEPTED={accepted}");
            if accepted {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            }
        }

        "reconnect" => {
            let mut exits_csv: Option<String> = None;
            let mut max_retries: u32 = 3;
            let mut user_stop_after: Option<usize> = None;
            let mut phone_stop_after: Option<usize> = None;

            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--exits" => match take_opt(&args, &mut i, "--exits") {
                        Ok(v) => exits_csv = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--max-retries" => match take_opt(&args, &mut i, "--max-retries") {
                        Ok(v) => match v.parse::<u32>() {
                            Ok(n) => max_retries = n,
                            Err(_) => {
                                eprintln!("Invalid --max-retries");
                                return ExitCode::from(1);
                            }
                        },
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--user-stop-after" => match take_opt(&args, &mut i, "--user-stop-after") {
                        Ok(v) => match v.parse::<usize>() {
                            Ok(n) => user_stop_after = Some(n),
                            Err(_) => {
                                eprintln!("Invalid --user-stop-after");
                                return ExitCode::from(1);
                            }
                        },
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--phone-stop-after" => match take_opt(&args, &mut i, "--phone-stop-after") {
                        Ok(v) => match v.parse::<usize>() {
                            Ok(n) => phone_stop_after = Some(n),
                            Err(_) => {
                                eprintln!("Invalid --phone-stop-after");
                                return ExitCode::from(1);
                            }
                        },
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    other => {
                        eprintln!("Unknown flag: {other}");
                        return ExitCode::from(1);
                    }
                }
                i += 1;
            }

            let Some(csv) = exits_csv else {
                eprintln!("Missing --exits");
                return ExitCode::from(1);
            };
            let codes: Vec<i32> = csv
                .split(',')
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().parse::<i32>().unwrap_or(1))
                .collect();

            let mut state = AutoReconnectState::Idle;
            let mut now = Instant::now();
            let target = ReconnectTarget::Wifi {
                serial: "192.168.1.50:5555".into(),
                ip: "192.168.1.50".into(),
                port: 5555,
            };

            let mut attempts: u32 = 0;
            let mut reason = "completed";

            if !codes.is_empty() && should_trigger_reconnect(true, codes[0] == 0, false, false) {
                let _ = state.on_unexpected_exit(now, true, target, 1);
                for (idx, code) in codes.iter().enumerate() {
                    if Some(idx) == user_stop_after {
                        state.cancel();
                        reason = "user";
                        break;
                    }
                    if Some(idx) == phone_stop_after {
                        state.cancel();
                        reason = "phone";
                        break;
                    }
                    if *code == 0 {
                        let _ = state.on_attempt_succeeded(1);
                        reason = "recovered";
                        break;
                    }
                    if attempts >= max_retries {
                        state.cancel();
                        reason = "cap";
                        break;
                    }
                    now += Duration::from_secs(60);
                    if let Some((_t, att, _max, gen_id)) = state.poll_due(now) {
                        attempts = att;
                        if attempts >= max_retries {
                            state.cancel();
                            reason = "cap";
                            break;
                        }
                        match state.on_attempt_failed(now, gen_id) {
                            ReconnectFailureOutcome::Exhausted { .. } => {
                                reason = "cap";
                                break;
                            }
                            ReconnectFailureOutcome::ScheduledRetry { .. } => {}
                            ReconnectFailureOutcome::Ignored => {}
                        }
                    }
                }
            }

            println!("ATTEMPTS={attempts}");
            println!("STOPPED_REASON={reason}");
            ExitCode::SUCCESS
        }

        other => {
            eprintln!("Unknown subcommand: {other}");
            ExitCode::from(1)
        }
    }
}
