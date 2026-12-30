//! Unshipped deterministic adversarial fixture binary for Milestone D provider
//! and interactive handoff testing (ADR 0017). Excluded from the shipping
//! Cargo workspace and never bundled in portable ZIP or MSI artifacts.

use std::io::Write;
use std::path::Path;

fn arg_val<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = arg_val(&args, "--mode").unwrap_or("version");
    match mode {
        "version" => {
            println!("provider-fixture 1.0.0");
        }
        "ok" => {
            let Some(in_path) = arg_val(&args, "--in") else {
                std::process::exit(2);
            };
            let Some(out_path) = arg_val(&args, "--out") else {
                std::process::exit(2);
            };
            let Ok(bytes) = std::fs::read(in_path) else {
                std::process::exit(3);
            };
            if std::fs::write(out_path, bytes).is_err() {
                std::process::exit(4);
            }
        }
        "crash" => {
            std::process::exit(42);
        }
        "hang" => {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
        "stderr-flood" => {
            let chunk = vec![b'E'; 4096];
            let mut err = std::io::stderr().lock();
            for _ in 0..128 {
                let _ = err.write_all(&chunk);
            }
            let _ = err.flush();
        }
        "extra-file" => {
            let Some(out_path) = arg_val(&args, "--out") else {
                std::process::exit(2);
            };
            let _ = std::fs::write(out_path, b"payload");
            if let Some(parent) = Path::new(out_path).parent() {
                let _ = std::fs::write(parent.join("unexpected_extra.tmp"), b"sneaky");
            }
        }
        "escape-write" => {
            let Some(escape_path) = arg_val(&args, "--escape") else {
                std::process::exit(2);
            };
            match std::fs::write(escape_path, b"escaped") {
                Ok(()) => {
                    println!("ESCAPE_ALLOWED");
                }
                Err(e) => {
                    println!("ESCAPE_DENIED:{:?}", e.kind());
                    std::process::exit(5);
                }
            }
        }
        "read-sentinel" => {
            let Some(sentinel_path) = arg_val(&args, "--sentinel") else {
                std::process::exit(2);
            };
            match std::fs::read(sentinel_path) {
                Ok(data) => {
                    println!("SENTINEL_READ_ALLOWED:{}", data.len());
                }
                Err(e) => {
                    println!("SENTINEL_READ_DENIED:{:?}", e.kind());
                    std::process::exit(6);
                }
            }
        }
        "malformed" => {
            let Some(out_path) = arg_val(&args, "--out") else {
                std::process::exit(2);
            };
            let _ = std::fs::write(out_path, b"NOT_A_VALID_MEDIA_OR_IMAGE_FILE");
        }
        "handoff-echo" => {
            let Some(echo_out) = arg_val(&args, "--echo-out") else {
                std::process::exit(2);
            };
            let mut body = String::new();
            for a in args.iter().skip(1) {
                body.push_str(a);
                body.push('\n');
            }
            if std::fs::write(echo_out, body.as_bytes()).is_err() {
                std::process::exit(7);
            }
        }
        _ => std::process::exit(99),
    }
}
