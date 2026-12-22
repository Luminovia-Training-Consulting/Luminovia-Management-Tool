//! CLI generator and drift gate for Rust-to-TypeScript wire contracts.

use luminovia_backend::ts_contracts;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let mode = args.next();
    if args.next().is_some() {
        eprintln!("usage: luminovia-ts-bindings --write | --check");
        return ExitCode::FAILURE;
    }

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let result = match mode.as_deref() {
        Some("--write") => ts_contracts::write_all(&root).map(|count| {
            println!("wrote {count} TypeScript contract files");
        }),
        Some("--check") => ts_contracts::check_all(&root).map(|count| {
            println!("verified {count} TypeScript contract files");
        }),
        _ => {
            eprintln!("usage: luminovia-ts-bindings --write | --check");
            return ExitCode::FAILURE;
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
