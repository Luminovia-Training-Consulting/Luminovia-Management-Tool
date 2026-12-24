//! CLI generator and drift gate for Rust-to-TypeScript wire and OpenAPI contracts.

use luminovia_db::accounts_openapi;
use luminovia_db::ts_contracts;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

const OPENAPI_REL_DIR: &str = "frontend/shared/generated/openapi";
const OPENAPI_INDEX: &str = "export type { paths, components, operations } from './accounts'\n";
const OPENAPI_FILES: &[&str] = &["accounts.ts", "index.ts"];

fn run_openapi_typescript(
    repo_root: &Path,
    input_json: &Path,
    output_ts: &Path,
) -> Result<(), String> {
    let abs_root = std::path::absolute(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    let abs_input = std::path::absolute(input_json).unwrap_or_else(|_| input_json.to_path_buf());
    let abs_output = std::path::absolute(output_ts).unwrap_or_else(|_| output_ts.to_path_buf());
    let local_bin = abs_root.join("node_modules/.bin").join(if cfg!(windows) {
        "openapi-typescript.cmd"
    } else {
        "openapi-typescript"
    });
    let mut cmd = if local_bin.is_file() {
        Command::new(local_bin)
    } else {
        let mut fallback = Command::new(if cfg!(windows) { "npx.cmd" } else { "npx" });
        fallback.args(["--no-install", "openapi-typescript"]);
        fallback
    };
    let output = cmd
        .current_dir(&abs_root)
        .arg(&abs_input)
        .arg("-o")
        .arg(&abs_output)
        .output()
        .map_err(|e| format!("failed to run openapi-typescript: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(format!(
            "openapi-typescript failed ({}):\n{stdout}{stderr}",
            output.status
        ));
    }
    Ok(())
}

fn generate_openapi_to_dir(repo_root: &Path, out_dir: &Path) -> Result<(), String> {
    let spec_dir = tempfile::tempdir().map_err(|e| format!("create temp dir: {e}"))?;
    let spec_path = spec_dir.path().join("accounts.json");
    fs::write(&spec_path, accounts_openapi::document_json().as_bytes())
        .map_err(|e| format!("write {}: {e}", spec_path.display()))?;

    fs::create_dir_all(out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    let accounts_path = out_dir.join("accounts.ts");
    run_openapi_typescript(repo_root, &spec_path, &accounts_path)?;

    let index_path = out_dir.join("index.ts");
    fs::write(&index_path, OPENAPI_INDEX.as_bytes())
        .map_err(|e| format!("write {}: {e}", index_path.display()))?;

    ts_contracts::run_oxfmt(repo_root, out_dir)
}

fn write_openapi(repo_root: &Path) -> Result<usize, String> {
    let out_dir = repo_root.join(OPENAPI_REL_DIR);
    fs::create_dir_all(&out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;

    let expected: BTreeSet<&str> = OPENAPI_FILES.iter().copied().collect();
    for entry in fs::read_dir(&out_dir).map_err(|e| format!("read {}: {e}", out_dir.display()))? {
        let entry = entry.map_err(|e| format!("read entry: {e}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".ts") && !expected.contains(name.as_str()) {
            fs::remove_file(entry.path())
                .map_err(|e| format!("remove stale {}: {e}", entry.path().display()))?;
        }
    }

    generate_openapi_to_dir(repo_root, &out_dir)?;
    Ok(OPENAPI_FILES.len())
}

fn check_openapi(repo_root: &Path) -> Result<usize, String> {
    let temp_dir = tempfile::tempdir().map_err(|e| format!("create temp dir: {e}"))?;
    generate_openapi_to_dir(repo_root, temp_dir.path())?;

    let out_dir = repo_root.join(OPENAPI_REL_DIR);
    if !out_dir.is_dir() {
        return Err(format!(
            "missing generated directory: {}",
            out_dir.display()
        ));
    }

    let expected: BTreeSet<&str> = OPENAPI_FILES.iter().copied().collect();
    let mut actual_names = BTreeSet::new();
    for entry in fs::read_dir(&out_dir).map_err(|e| format!("read {}: {e}", out_dir.display()))? {
        let entry = entry.map_err(|e| format!("read entry: {e}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".ts") {
            actual_names.insert(name);
        }
    }

    let mut errors = Vec::new();
    for &name in OPENAPI_FILES {
        if !actual_names.contains(name) {
            errors.push(format!("missing: {OPENAPI_REL_DIR}/{name}"));
        }
    }
    for name in &actual_names {
        if !expected.contains(name.as_str()) {
            errors.push(format!("stale: {OPENAPI_REL_DIR}/{name}"));
        }
    }
    for &name in OPENAPI_FILES {
        if !actual_names.contains(name) {
            continue;
        }
        let expected_path = temp_dir.path().join(name);
        let want = fs::read(&expected_path)
            .map_err(|e| format!("read {}: {e}", expected_path.display()))?;
        let actual_path = out_dir.join(name);
        match fs::read(&actual_path) {
            Ok(got) if got == want => {}
            Ok(_) => errors.push(format!("drift: {OPENAPI_REL_DIR}/{name}")),
            Err(e) => errors.push(format!("read {OPENAPI_REL_DIR}/{name}: {e}")),
        }
    }

    if errors.is_empty() {
        Ok(OPENAPI_FILES.len())
    } else {
        Err(format!(
            "OpenAPI TypeScript bindings are out of sync:\n{}",
            errors.join("\n")
        ))
    }
}

/// Dispatches TypeScript and OpenAPI binding CLI arguments (excluding the subcommand name).
pub fn run_cli(args: &[OsString]) -> ExitCode {
    let [mode_os] = args else {
        eprintln!("usage: luminovia-ts-bindings --write | --check");
        return ExitCode::FAILURE;
    };
    let Some(mode) = mode_os.to_str() else {
        eprintln!("usage: luminovia-ts-bindings --write | --check");
        return ExitCode::FAILURE;
    };

    let root = crate::repo_root();

    let result = match mode {
        "--write" => ts_contracts::write_all(&root).and_then(|ts_count| {
            let openapi_count = write_openapi(&root)?;
            println!(
                "wrote {ts_count} TypeScript contract files and {openapi_count} OpenAPI binding files"
            );
            Ok(())
        }),
        "--check" => match (ts_contracts::check_all(&root), check_openapi(&root)) {
            (Ok(ts_count), Ok(openapi_count)) => {
                println!(
                    "verified {ts_count} TypeScript contract files and {openapi_count} OpenAPI binding files"
                );
                Ok(())
            }
            (Err(ts_err), Ok(_)) => Err(ts_err),
            (Ok(_), Err(openapi_err)) => Err(openapi_err),
            (Err(ts_err), Err(openapi_err)) => Err(format!("{ts_err}\n{openapi_err}")),
        },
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
