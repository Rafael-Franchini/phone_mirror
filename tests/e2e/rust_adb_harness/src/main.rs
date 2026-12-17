use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use phone_mirror_adb::{
    check_phone_stopped_auth, check_phone_stopped_auth_to, constant_time_eq, hmac_sha256_hex,
    notify_pc_stopped_auth, notify_pc_stopped_auth_to, request_stream_authorization_with_pin,
    request_stream_authorization_with_pin_to, resolve_adb_path_with, verify_phone_stop_packet,
    AdbClient, AdbError, StreamAuthSession,
};

fn take_opt(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    if *i + 1 >= args.len() {
        return Err(format!("Missing value for {flag}"));
    }
    *i += 1;
    Ok(args[*i].clone())
}

fn split_semicolon_paths(s: &str) -> Vec<PathBuf> {
    s.split(';')
        .filter(|part| !part.trim().is_empty())
        .map(PathBuf::from)
        .collect()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: rust_adb_harness <subcommand> [args...]");
        return ExitCode::from(1);
    }

    match args[1].as_str() {
        "resolve-adb-new" => match AdbClient::new() {
            Ok(client) => {
                println!("OK|{}", client.get_adb_path().display());
                ExitCode::SUCCESS
            }
            Err(AdbError::NotFound) => {
                println!("ERR|NotFound|ADB binary not found");
                ExitCode::from(2)
            }
            Err(e) => {
                println!("ERR|Other|{e}");
                ExitCode::from(1)
            }
        },

        "resolve-adb-with" => {
            let mut exe_dir: Option<PathBuf> = None;
            let mut env_adb: Option<PathBuf> = None;
            let mut winget_root: Option<PathBuf> = None;
            let mut sdk_dirs: Vec<PathBuf> = Vec::new();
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
                    "--env-adb" => match take_opt(&args, &mut i, "--env-adb") {
                        Ok(v) => env_adb = Some(PathBuf::from(v)),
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
                    "--sdk-dirs" => match take_opt(&args, &mut i, "--sdk-dirs") {
                        Ok(v) => sdk_dirs.extend(split_semicolon_paths(&v)),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--path-dirs" => match take_opt(&args, &mut i, "--path-dirs") {
                        Ok(v) => path_dirs.extend(split_semicolon_paths(&v)),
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

            match resolve_adb_path_with(
                exe_dir.as_deref(),
                env_adb.as_deref(),
                winget_root.as_deref(),
                &sdk_dirs,
                &path_dirs,
            ) {
                Ok(p) => {
                    println!("OK|{}", p.display());
                    ExitCode::SUCCESS
                }
                Err(AdbError::NotFound) => {
                    println!("ERR|NotFound|ADB binary not found");
                    ExitCode::from(2)
                }
                Err(e) => {
                    println!("ERR|Other|{e}");
                    ExitCode::from(1)
                }
            }
        }

        "pair" => {
            let mut adb_path: Option<PathBuf> = None;
            let mut ip_port: Option<String> = None;
            let mut code: Option<String> = None;

            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--adb-path" => match take_opt(&args, &mut i, "--adb-path") {
                        Ok(v) => adb_path = Some(PathBuf::from(v)),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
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

            let (Some(adb), Some(addr), Some(pairing_code)) = (adb_path, ip_port, code) else {
                eprintln!("Missing required flags for pair");
                return ExitCode::from(1);
            };

            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("Tokio init failed: {e}");
                    return ExitCode::from(1);
                }
            };

            let client = AdbClient::from_path(adb);
            match rt.block_on(client.pair(&addr, &pairing_code)) {
                Ok(msg) => {
                    println!("OK|{msg}");
                    ExitCode::SUCCESS
                }
                Err(AdbError::InvalidInput(m)) => {
                    println!("ERR|InvalidInput|{m}");
                    ExitCode::from(2)
                }
                Err(AdbError::ProcessFailed(m)) => {
                    println!("ERR|ProcessFailed|{m}");
                    ExitCode::from(3)
                }
                Err(AdbError::Timeout) => {
                    println!("ERR|Timeout|Timed out");
                    ExitCode::from(4)
                }
                Err(e) => {
                    println!("ERR|Other|{e}");
                    ExitCode::from(1)
                }
            }
        }

        "hmac" => {
            let mut key: Option<String> = None;
            let mut msg: Option<String> = None;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--key" => match take_opt(&args, &mut i, "--key") {
                        Ok(v) => key = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--msg" => match take_opt(&args, &mut i, "--msg") {
                        Ok(v) => msg = Some(v),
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
            let (Some(k), Some(m)) = (key, msg) else {
                eprintln!("Missing --key or --msg");
                return ExitCode::from(1);
            };
            println!("{}", hmac_sha256_hex(k.as_bytes(), m.as_bytes()));
            ExitCode::SUCCESS
        }

        "const-eq" => {
            let mut a: Option<String> = None;
            let mut b: Option<String> = None;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--a" => match take_opt(&args, &mut i, "--a") {
                        Ok(v) => a = Some(v),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    },
                    "--b" => match take_opt(&args, &mut i, "--b") {
                        Ok(v) => b = Some(v),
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
            let (Some(sa), Some(sb)) = (a, b) else {
                eprintln!("Missing --a or --b");
                return ExitCode::from(1);
            };
            println!("{}", constant_time_eq(sa.as_bytes(), sb.as_bytes()));
            ExitCode::SUCCESS
        }

        "auth-request" => {
            let mut target: Option<String> = None;
            let mut pin: Option<String> = None;
            let mut timeout_ms: u64 = 1500;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--target" => match take_opt(&args, &mut i, "--target") {
                        Ok(v) => target = Some(v),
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
                    "--timeout-ms" => match take_opt(&args, &mut i, "--timeout-ms") {
                        Ok(v) => match v.parse::<u64>() {
                            Ok(ms) => timeout_ms = ms,
                            Err(_) => {
                                eprintln!("Invalid --timeout-ms");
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

            let (Some(tgt), Some(p)) = (target, pin) else {
                eprintln!("Missing --target or --pin");
                return ExitCode::from(1);
            };

            let res = if let Ok(addr) = tgt.parse::<SocketAddr>() {
                request_stream_authorization_with_pin_to(
                    addr,
                    &p,
                    Duration::from_millis(timeout_ms),
                )
            } else {
                request_stream_authorization_with_pin(&tgt, &p)
            };

            match res {
                Ok(sess) => {
                    println!(
                        "OK|{}|{}|{}",
                        sess.target_ip, sess.pin, sess.session_token
                    );
                    ExitCode::SUCCESS
                }
                Err(AdbError::InvalidInput(m)) => {
                    println!("ERR|InvalidInput|{m}");
                    ExitCode::from(2)
                }
                Err(AdbError::AuthFailed) => {
                    println!("ERR|AuthFailed|Auth failed");
                    ExitCode::from(3)
                }
                Err(AdbError::StreamRejected) => {
                    println!("ERR|StreamRejected|Rejected");
                    ExitCode::from(4)
                }
                Err(AdbError::Timeout) => {
                    println!("ERR|Timeout|Timed out");
                    ExitCode::from(5)
                }
                Err(e) => {
                    println!("ERR|Other|{e}");
                    ExitCode::from(1)
                }
            }
        }

        "notify-pc-stop" => {
            let mut target: Option<String> = None;
            let mut pin: Option<String> = None;
            let mut token: Option<String> = None;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--target" => match take_opt(&args, &mut i, "--target") {
                        Ok(v) => target = Some(v),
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
            let (Some(tgt), Some(p), Some(tok)) = (target, pin, token) else {
                eprintln!("Missing required flags for notify-pc-stop");
                return ExitCode::from(1);
            };
            if let Ok(addr) = tgt.parse::<SocketAddr>() {
                let sess = StreamAuthSession {
                    target_ip: addr.ip().to_string(),
                    pin: p,
                    session_token: tok,
                };
                notify_pc_stopped_auth_to(addr, &sess);
            } else {
                let sess = StreamAuthSession {
                    target_ip: tgt,
                    pin: p,
                    session_token: tok,
                };
                notify_pc_stopped_auth(&sess);
            }
            println!("OK");
            ExitCode::SUCCESS
        }

        "check-phone-stop" => {
            let mut target: Option<String> = None;
            let mut pin: Option<String> = None;
            let mut token: Option<String> = None;
            let mut timeout_ms: u64 = 1000;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--target" => match take_opt(&args, &mut i, "--target") {
                        Ok(v) => target = Some(v),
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
                    "--timeout-ms" => match take_opt(&args, &mut i, "--timeout-ms") {
                        Ok(v) => match v.parse::<u64>() {
                            Ok(ms) => timeout_ms = ms,
                            Err(_) => {
                                eprintln!("Invalid --timeout-ms");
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
            let (Some(tgt), Some(p), Some(tok)) = (target, pin, token) else {
                eprintln!("Missing required flags for check-phone-stop");
                return ExitCode::from(1);
            };
            let stopped = if let Ok(addr) = tgt.parse::<SocketAddr>() {
                let sess = StreamAuthSession {
                    target_ip: addr.ip().to_string(),
                    pin: p,
                    session_token: tok,
                };
                check_phone_stopped_auth_to(addr, &sess, Duration::from_millis(timeout_ms))
            } else {
                let sess = StreamAuthSession {
                    target_ip: tgt,
                    pin: p,
                    session_token: tok,
                };
                check_phone_stopped_auth(&sess)
            };
            println!("{stopped}");
            ExitCode::SUCCESS
        }

        "verify-phone-stop" => {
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
            let (Some(pkt), Some(src), Some(tgt), Some(p), Some(tok)) =
                (packet, src_ip, target_ip, pin, token)
            else {
                eprintln!("Missing required flags for verify-phone-stop");
                return ExitCode::from(1);
            };
            let sess = StreamAuthSession {
                target_ip: tgt,
                pin: p,
                session_token: tok,
            };
            println!("{}", verify_phone_stop_packet(&pkt, src, &sess));
            ExitCode::SUCCESS
        }

        other => {
            eprintln!("Unknown subcommand: {other}");
            ExitCode::from(1)
        }
    }
}
