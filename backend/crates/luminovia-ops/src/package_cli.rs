//! Build-only entry point for the updater's release packaging command.
use crate::updater::packer;
use std::{ffi::OsString, process::ExitCode};

const USAGE: &str =
    "Usage: luminovia-package --package-release --output DIR [--commit SHA] [--source-root DIR]";

/// Dispatches release packaging arguments (excluding the subcommand name).
pub fn run_cli(args: &[OsString]) -> ExitCode {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_only_dispatches_release_packaging() {
        assert_eq!(run_cli(&["--help".into()]), ExitCode::SUCCESS);
        for mode in ["--once", "--check", "--installed", "--plan-migrations"] {
            assert_eq!(run_cli(&[mode.into()]), ExitCode::from(2));
        }
        // The shared parser rejects the missing output directory.
        assert_eq!(run_cli(&["--package-release".into()]), ExitCode::FAILURE);
    }
}
