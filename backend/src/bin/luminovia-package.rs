//! Build-only entry point for the updater's release packaging command.
use std::{ffi::OsString, process::ExitCode};

// The updater also uses controller constants and platform-specific helpers.
#[allow(dead_code)]
#[path = "updater/package_config.rs"]
mod config;
#[allow(dead_code)]
#[path = "updater/packer.rs"]
mod packer;

const USAGE: &str =
    "Usage: luminovia-package --package-release --output DIR [--commit SHA] [--source-root DIR]";

fn run(args: &[OsString]) -> ExitCode {
    match args {
        [mode, rest @ ..] if mode == "--package-release" => match packer::run_package(rest) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        },
        [flag] if flag == "--help" || flag == "-h" => {
            eprintln!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn main() -> ExitCode {
    run(&std::env::args_os().skip(1).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_only_dispatches_release_packaging() {
        assert_eq!(run(&["--help".into()]), ExitCode::SUCCESS);
        for mode in ["--once", "--check", "--installed", "--plan-migrations"] {
            assert_eq!(run(&[mode.into()]), ExitCode::from(2));
        }
        // The shared parser rejects the missing output directory.
        assert_eq!(run(&["--package-release".into()]), ExitCode::FAILURE);
    }
}
