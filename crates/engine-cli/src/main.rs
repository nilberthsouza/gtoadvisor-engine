//! `gtoadvisor-engine`: reads one request from stdin, writes NDJSON messages to stdout.
//! Logs go to stderr only.

use std::io::{Read, Write};

fn main() {
    let mut input = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut input) {
        eprintln!("[ERROR] cannot read stdin: {e}");
        std::process::exit(engine_core::ErrorCode::Internal.exit_code());
    }
    let (messages, code) = engine_cli::handle(&input);
    let mut out = std::io::stdout().lock();
    for message in messages {
        match message.to_line() {
            Ok(line) => {
                if writeln!(out, "{line}").is_err() {
                    std::process::exit(engine_core::ErrorCode::Internal.exit_code());
                }
            }
            Err(e) => {
                eprintln!("[ERROR] {e}");
                std::process::exit(e.code.exit_code());
            }
        }
    }
    let _ = out.flush();
    std::process::exit(code);
}
