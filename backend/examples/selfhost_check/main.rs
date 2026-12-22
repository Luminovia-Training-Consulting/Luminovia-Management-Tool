//! Exercise the real provisioner with fresh, private fixtures. No production
//! env file is read. Errors must not include generated configuration.
mod compose;
mod gateway;
mod keys;
mod policy;
mod routes;
mod standalone;

use serde_json::Value;
use std::{
    collections::BTreeMap,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
type Env = BTreeMap<String, String>;
type Check<T> = Result<T, &'static str>;
const PORTAL: &str = "https://portal.example.invalid";
const API: &str = "https://portal.example.invalid/backend";
const TOTP: &str = "--enable-authenticator";
const NOTICES: &str = "--enable-authenticator-security-notices";

fn docker(args: &[&str], timeout_seconds: u64) -> Check<String> {
    // Limit both runtime and output. Never include Docker's diagnostic stream
    // in the error: Compose may echo interpolation values on failure.
    let mut child = Command::new("timeout")
        .args(["--kill-after=5s", &format!("{timeout_seconds}s"), "docker"])
        .args(args)
        .env_remove("PORTAL_TOTP_ENABLED")
        .env_remove("PORTAL_TOTP_SECURITY_MAIL_ENABLED")
        .env_remove("COMPOSE_PROFILES")
        .env_remove("COMPOSE_FILE")
        .env_remove("PORTAL_RUST_STORAGE_ONLY")
        .env_remove("PORTAL_RUST_INSTALLATION_ID")
        .env_remove("PORTAL_RUST_MAIL_GID")
        .env_remove("PORTAL_RUST_REMOVAL_GID")
        .env_remove("PORTAL_RUST_REMOVAL_UID")
        .env("PORTAL_DOMAIN", "portal.example.invalid")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "cannot start bounded Docker command")?;
    let limit = 8 * 1024 * 1024;
    let mut bytes = Vec::new();
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("missing Docker stdout pipe");
    };
    let read = stdout.take(limit + 1).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() as u64 > limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err("invalid or oversized Docker response");
    }
    if !child.wait().is_ok_and(|s| s.success()) {
        return Err("Docker command failed, output withheld");
    }
    String::from_utf8(bytes).map_err(|_| "invalid Docker output")
}

fn text(path: &Path) -> Check<&str> {
    path.to_str().ok_or("expected UTF-8 path")
}
fn render(here: &Path, file: Option<&Path>, native: bool) -> Check<Value> {
    let conf = here.join("compose.yml");
    let overlay = here.join("compose.native.yml");
    let mut files = vec![conf.as_path()];
    if native {
        files.push(&overlay);
    }
    render_stack(here, file, &files)
}

fn render_stack(here: &Path, file: Option<&Path>, files: &[&Path]) -> Check<Value> {
    let mut args = vec![
        "compose",
        "--project-directory",
        text(here)?,
        "--env-file",
        text(file.unwrap_or(Path::new("/dev/null")))?,
    ];
    for file in files {
        args.extend(["-f", text(file)?]);
    }
    args.extend(["config", "--format", "json"]);
    serde_json::from_str(&docker(&args, 60)?).map_err(|_| "invalid rendered Compose document")
}

fn parse(data: &str) -> Check<Env> {
    let mut values = Env::new();
    for line in data.lines() {
        let (key, quoted) = line.split_once('=').ok_or("invalid environment line")?;
        let value = quoted
            .strip_prefix('\'')
            .and_then(|v| v.strip_suffix('\''))
            .ok_or("unquoted environment value")?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            || value.contains(['\'', '\0', '\r'])
            || values.insert(key.into(), value.into()).is_some()
        {
            return Err("invalid or repeated environment key");
        }
    }
    Ok(values)
}

fn binary() -> Check<PathBuf> {
    if let Some(path) = env::var_os("LUMINOVIA_MAINTENANCE_BINARY") {
        let path = PathBuf::from(path);
        if !path.is_absolute() || !path.is_file() {
            return Err("expected absolute maintenance binary path");
        }
        return Ok(path);
    }
    artifact(
        Path::new(env!("CARGO_MANIFEST_DIR")),
        "luminovia-maintenance",
        &["--features", "finance-db"],
    )
}

fn artifact(dir: &Path, name: &str, options: &[&str]) -> Check<PathBuf> {
    // Cargo supplies the selected target directory and toolchain. Resolve
    // the actual artifact from its build messages instead of guessing it.
    let output = Command::new(env!("CARGO"))
        .current_dir(dir)
        .args(["build", "--locked", "--bin", name, "--message-format=json"])
        .args(options)
        .output()
        .map_err(|_| "could not start Cargo")?;
    if !output.status.success() {
        return Err("failed to build selfhost verification tool");
    }
    output
        .stdout
        .split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find(|row| row["reason"] == "compiler-artifact" && row["target"]["name"] == name)
        .and_then(|row| row["executable"].as_str().map(PathBuf::from))
        .ok_or("missing verification artifact")
}
fn generate(
    bin: &Path,
    out: &Path,
    portal: &str,
    api: &str,
    data: &Path,
    flags: &[&str],
) -> Check<bool> {
    let status = Command::new(bin)
        .env_clear()
        .args([
            "--generate-env",
            "--output",
            text(out)?,
            "--portal-origin",
            portal,
            "--api-origin",
            api,
            "--data-dir",
            text(data)?,
        ])
        .args(flags)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "cannot run provisioner")?;
    match status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err("provisioner terminated unexpectedly"),
    }
}
fn files(out: &Path) -> Check<[PathBuf; 3]> {
    let path = text(out)?;
    Ok([
        out.to_owned(),
        format!("{path}.public.env").into(),
        format!("{path}.notification.env").into(),
    ])
}
#[cfg(unix)]
fn is_private_file(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o777 == 0o600
}

#[cfg(not(unix))]
fn is_private_file(_meta: &fs::Metadata) -> bool {
    false
}

fn read(path: &Path) -> Check<String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "missing generated file")?;
    if !meta.is_file() || !is_private_file(&meta) || meta.len() > 1024 * 1024 {
        return Err("unsafe generated file");
    }
    fs::read_to_string(path).map_err(|_| "unreadable generated configuration")
}
fn validate_native(here: &Path, legacy: &Value, native: &Value) -> Check<()> {
    let services = native["services"]
        .as_object()
        .ok_or("missing native services")?;
    let baseline = legacy["services"]
        .as_object()
        .ok_or("missing baseline services")?;
    if baseline.contains_key("functions")
        || services.contains_key("functions")
        || services.len() != baseline.len()
    {
        return Err("native profile must not contain the retired Edge service");
    }
    for (name, service) in services {
        if baseline
            .get(name)
            .is_none_or(|v| v["image"] != service["image"])
        {
            return Err("unexpected native service image");
        }
        if service["volumes"].as_array().is_some_and(|vols| {
            vols.iter().any(|v| {
                v["target"]
                    .as_str()
                    .is_some_and(|t| t.starts_with("/home/deno/"))
            })
        }) {
            return Err("unexpected Edge mount in native profile");
        }
    }
    gateway_mount(here, native)
}

fn gateway_mount(here: &Path, native: &Value) -> Check<()> {
    let source = here.join("envoy/cds.native.yaml");
    let mounts = native["services"]["api-gw"]["volumes"]
        .as_array()
        .ok_or("missing gateway mounts")?;
    let mut found = mounts
        .iter()
        .filter(|v| v["target"] == "/etc/envoy/cds.yaml");
    let mount = found.next().ok_or("missing native clusters")?;
    if found.next().is_some()
        || mount["type"] != "bind"
        || mount["source"] != text(&source)?
        || mount["read_only"] != true
    {
        return Err("native cluster mount must be unique and read-only");
    }
    Ok(())
}

fn check_inputs(bin: &Path, dir: &Path, data: &Path) -> Check<()> {
    for (portal, api, directory, flags) in [
        ("http://portal.example.invalid", API, data, &[][..]),
        (
            PORTAL,
            "https://user:password@portal.example.invalid/backend",
            data,
            &[],
        ),
        ("https://portal.example.invalid/path", API, data, &[]),
        (PORTAL, API, Path::new("relative"), &[]),
        (PORTAL, API, data, &[NOTICES]),
        (PORTAL, API, data, &[TOTP, TOTP]),
        (PORTAL, API, data, &[TOTP, "true"]),
    ] {
        let out = dir.join("invalid.env");
        if generate(bin, &out, portal, api, directory, flags)?
            || files(&out)?
                .iter()
                .any(|p| !matches!(p.try_exists(), Ok(false)))
        {
            return Err("invalid generator arguments accepted or wrote files");
        }
    }
    Ok(())
}

#[cfg(unix)]
fn create_private_workspace() -> Check<tempfile::TempDir> {
    use std::os::unix::fs::PermissionsExt;
    tempfile::Builder::new()
        .prefix("luminovia-selfhost-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .map_err(|_| "cannot create private workspace")
}

#[cfg(not(unix))]
fn create_private_workspace() -> Check<tempfile::TempDir> {
    Err("selfhost_check requires Unix file permissions and /dev/null")
}

fn validate(routing: bool) -> Check<()> {
    let temp = create_private_workspace()?;
    let bin = binary()?;
    let here = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("missing repository root")?
        .join("deploy/hostinger/selfhost");
    let dir = temp.path();
    let data = dir.join("data");
    check_inputs(&bin, dir, &data)?;
    for (name, flags, enabled, notices) in [
        ("default.env", &[][..], false, false),
        ("transport.env", &[TOTP], true, false),
        ("enabled.env", &[TOTP, NOTICES], true, true),
    ] {
        let out = dir.join(name);
        if !generate(&bin, &out, PORTAL, API, &data, flags)? {
            return Err("environment generation failed");
        }
        let paths = files(&out)?;
        let original = paths.iter().map(|p| read(p)).collect::<Check<Vec<_>>>()?;
        let server = parse(&original[0])?;
        if server.get("PORTAL_TOTP_ENABLED") != Some(&enabled.to_string())
            || server.get("PORTAL_TOTP_SECURITY_MAIL_ENABLED") != Some(&notices.to_string())
        {
            return Err("unexpected authenticator defaults");
        }
        let base = render(&here, Some(&out), false)?;
        compose::auth(&base["services"]["auth"]["environment"], enabled, notices)?;
        if enabled {
            continue;
        }
        let browser = parse(&original[1])?;
        keys::check(&server, &browser)?;
        if browser.get("VITE_SUPABASE_URL").map(String::as_str) != Some(API)
            || browser.get("VITE_SUPABASE_PUBLISHABLE_KEY")
                != server.get("SUPABASE_PUBLISHABLE_KEY")
        {
            return Err("browser configuration mismatch");
        }
        if !original[2].contains("PORTAL_NOTIFICATION_MAIL_ENABLED='false'")
            || !original[2].contains(&server["MAIL_RELAY_PASSWORD"])
            || !original[2].contains(&server["SERVICE_ROLE_KEY"])
            || original[1].contains(&server["MAIL_RELAY_PASSWORD"])
            || original[1].contains(&server["PORTAL_MAIL_RELAY_CONTROL_TOKEN"])
        {
            return Err("notification or public configuration mismatch");
        }
        if generate(&bin, &out, PORTAL, API, &data, flags)? {
            return Err("generator allowed an overwrite");
        }
        for (path, before) in paths.iter().zip(original) {
            if read(path)? != before {
                return Err("generator changed an existing file");
            }
        }
        compose::services(&base, &data)?;
        policy::check(&base, &server)?;
        let native = render(&here, Some(&out), true)?;
        validate_native(&here, &base, &native)?;
        compose::auth(&native["services"]["auth"]["environment"], false, false)?;
        standalone::check(&bin, &here, &out, dir, &base)?;
        if routing {
            let image = base["services"]["api-gw"]["image"]
                .as_str()
                .ok_or("missing gateway image")?;
            gateway::check(&here, dir, &server, image)?;
        }
    }
    let web = render(
        here.parent().ok_or("missing hostinger directory")?,
        None,
        false,
    )?
    .to_string()
    .to_ascii_lowercase();
    if web.contains("clamav") || web.contains("scanner") {
        return Err("unexpected web scanner configuration");
    }
    Ok(())
}

fn main() -> Check<()> {
    let routing = match env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--gateway-routing" => true,
        _ => return Err("expected optional --gateway-routing"),
    };
    validate(routing)?;
    println!(
        "PASS: private generation, JWT signatures, public key separation, legacy, transitional and schema-5 Compose, authentication and web isolation"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_environment_files_are_rejected() {
        for value in [
            "KEY=plaintext",
            "KEY='one'\nKEY='two'",
            "KEY='invalid'quote'",
            "KEY='unterminated",
            "='empty'",
        ] {
            assert!(parse(value).is_err());
        }
        assert_eq!(parse("KEY='a=b'\n").unwrap()["KEY"], "a=b");
    }
    #[test]
    fn native_profile_rejects_edge_or_writable_cluster_mounts() {
        let base = serde_json::json!({"services":{"api-gw":{"image":"test"}}});
        let source = Path::new("/test").join("envoy/cds.native.yaml");
        let mut native = serde_json::json!({"services":{"api-gw":{"image":"test","volumes":[{"type":"bind","read_only":true,"target":"/etc/envoy/cds.yaml","source":source.to_str().unwrap()}]}}});
        let validate = |v: &Value| validate_native(Path::new("/test"), &base, v);
        assert!(validate(&native).is_ok());
        let mut with_functions = native.clone();
        with_functions["services"]["functions"] = serde_json::json!({});
        assert!(validate(&with_functions).is_err());
        assert!(validate(&base).is_err());
        native["services"]["api-gw"]["volumes"][0]["read_only"] = Value::Bool(false);
        assert!(validate(&native).is_err());
    }
}
