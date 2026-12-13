//! `gtoadvisor-engine`: reads one request from stdin, writes NDJSON messages to stdout.
//! Logs go to stderr only.

use std::io::{Read, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(command(&args));
    }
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

/// `preset <sizing> <pot type> <depth>`: print the explicit values a preset stands for.
fn command(args: &[String]) -> i32 {
    let result = match args {
        [name, sizing, pot, depth] if name == "preset" => engine_cli::preset(sizing, pot, depth),
        _ => Err(engine_core::EngineError::invalid_request(
            "usage: gtoadvisor-engine preset <sizing> <srp|3bet|4bet> <depth in bb>, or a request \
             on stdin with no arguments",
        )),
    };
    match result {
        Ok(value) => {
            println!("{value:#}");
            0
        }
        Err(e) => {
            eprintln!("[ERROR] {e}");
            e.code.exit_code()
        }
    }
}
