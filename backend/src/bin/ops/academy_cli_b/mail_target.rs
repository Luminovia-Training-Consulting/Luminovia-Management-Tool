//! Ports of `academy-mail-profile.mjs` and `academy-target.mjs`.

use super::tools::academy_plan;
use super::{CliError, is_canonical_uuid, is_valid_edition, read_bounded_stdin, repo_root};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::process::ExitCode;

const MAIL_OVERLAY_REL: &str = "deploy/academy/compose.native-mail.yml";
const MAIL_DIR_KEYS: [&str; 3] = [
    "ACADEMY_MAIL_SOCKET_DIR",
    "ACADEMY_MAIL_CREDENTIAL_DIR",
    "ACADEMY_MAIL_BINARY_DIR",
];
const MAIL_ID_KEYS: [&str; 2] = ["ACADEMY_MAIL_WORKER_UID", "ACADEMY_MAIL_WORKER_GID"];

/// Verified mail worker directory layout when native mail profile is enabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcademyMailProfile {
    pub socket: String,
    pub credentials: String,
    pub binaries: String,
}

fn posix_resolve(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    if segments.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", segments.join("/"))
    }
}

/// Validate the native Academy mail worker environment profile.
pub fn academy_mail_profile(
    env: &BTreeMap<String, String>,
) -> Result<Option<AcademyMailProfile>, CliError> {
    let any_present = MAIL_DIR_KEYS
        .iter()
        .chain(MAIL_ID_KEYS.iter())
        .any(|k| env.contains_key(*k));
    if !any_present {
        return Ok(None);
    }
    let mut dirs = Vec::with_capacity(3);
    for key in MAIL_DIR_KEYS {
        let Some(path) = env.get(key) else {
            return Err(CliError::new("academy_mail_profile_invalid"));
        };
        if !path.starts_with('/')
            || path != path.trim()
            || path
                .chars()
                .any(|c| c.is_control() || c == '\\' || c == '$')
            || path.split('/').any(|seg| seg == "..")
        {
            return Err(CliError::new("academy_mail_profile_invalid"));
        }
        let resolved = posix_resolve(path);
        if resolved == "/" {
            return Err(CliError::new("academy_mail_profile_invalid"));
        }
        dirs.push(resolved);
    }
    for key in MAIL_ID_KEYS {
        let Some(raw) = env.get(key) else {
            return Err(CliError::new("academy_mail_profile_invalid"));
        };
        if raw.is_empty()
            || raw.starts_with('0')
            || !raw.bytes().all(|b| b.is_ascii_digit())
            || raw.parse::<u64>().ok().is_none_or(|v| v >= 4_294_967_295)
        {
            return Err(CliError::new("academy_mail_profile_invalid"));
        }
    }
    Ok(Some(AcademyMailProfile {
        socket: dirs.remove(0),
        credentials: dirs.remove(0),
        binaries: dirs.remove(0),
    }))
}

/// Return the Docker Compose `-f` overlay arguments when native mail is configured.
pub fn academy_mail_overlay(
    env: &BTreeMap<String, String>,
    relative: bool,
) -> Result<Vec<String>, CliError> {
    if academy_mail_profile(env)?.is_none() {
        return Ok(Vec::new());
    }
    let path = if relative {
        MAIL_OVERLAY_REL.to_owned()
    } else {
        repo_root()?
            .join(MAIL_OVERLAY_REL)
            .to_string_lossy()
            .into_owned()
    };
    Ok(vec!["-f".to_owned(), path])
}

fn pick_fields(value: Option<&Value>, keys: &[&str]) -> Value {
    let mut out = Map::with_capacity(keys.len());
    for &key in keys {
        if let Some(v) = value.and_then(|obj| obj.get(key))
            && !v.is_null()
        {
            out.insert(key.to_owned(), v.clone());
        }
    }
    Value::Object(out)
}

/// Project bounded target fields and validate via `luminovia-maintenance --academy-target`.
pub async fn academy_target(input: &Value) -> Result<Value, CliError> {
    const TARGET_KEYS: &[&str] = &[
        "installation_id",
        "edition",
        "portal_origin",
        "api_base_url",
        "compose_project",
        "backend_network",
        "data_directory",
        "backup_directory",
    ];
    const SHARED_RUNTIME: &[&str] = &[
        "ACADEMY_INSTALLATION_ID",
        "ACADEMY_EDITION",
        "COMPOSE_PROJECT_NAME",
        "PORTAL_BACKEND_NETWORK",
        "PORTAL_DATA_DIR",
        "PORTAL_WWW_DIR",
    ];
    const PUBLIC_KEYS: &[&str] = &[
        "PORTAL_DOMAIN",
        "PORTAL_APP_ORIGIN",
        "SUPABASE_PUBLIC_URL",
        "SUPABASE_PUBLISHABLE_KEY",
    ];
    let mode = input.get("mode").and_then(Value::as_str).unwrap_or("");
    let mut identity_keys = Vec::with_capacity(TARGET_KEYS.len() + 2);
    identity_keys.extend_from_slice(&["version", "browser_directory"]);
    identity_keys.extend_from_slice(TARGET_KEYS);

    let mut payload = Map::new();
    payload.insert("mode".to_owned(), Value::String(mode.to_owned()));
    if let Some(root) = input.get("root") {
        payload.insert("root".to_owned(), root.clone());
    }
    payload.insert(
        "identity".to_owned(),
        pick_fields(input.get("identity"), &identity_keys),
    );

    if mode == "database" {
        let mut runtime_keys = Vec::with_capacity(SHARED_RUNTIME.len() + 1);
        runtime_keys.extend_from_slice(SHARED_RUNTIME);
        runtime_keys.push("POSTGRES_DB");
        payload.insert(
            "runtime".to_owned(),
            pick_fields(input.get("runtime"), &runtime_keys),
        );
        payload.insert(
            "expected".to_owned(),
            pick_fields(
                input.get("expected"),
                &["installation_id", "edition", "release_commit"],
            ),
        );
        let receipt = input.get("receipt");
        let mut receipt_obj = Map::new();
        if let Some(v) = receipt.and_then(|r| r.get("version")) {
            receipt_obj.insert("version".to_owned(), v.clone());
        }
        if let Some(v) = receipt.and_then(|r| r.get("state")) {
            receipt_obj.insert("state".to_owned(), v.clone());
        }
        receipt_obj.insert(
            "release".to_owned(),
            pick_fields(
                receipt.and_then(|r| r.get("release")),
                &["installation_id", "edition", "source_revision"],
            ),
        );
        payload.insert("receipt".to_owned(), Value::Object(receipt_obj));
    } else if mode == "install" || mode == "host" {
        payload.insert(
            "config".to_owned(),
            pick_fields(input.get("config"), TARGET_KEYS),
        );
        let mut runtime_keys = Vec::with_capacity(SHARED_RUNTIME.len() + PUBLIC_KEYS.len() + 4);
        runtime_keys.extend_from_slice(SHARED_RUNTIME);
        runtime_keys.extend_from_slice(PUBLIC_KEYS);
        if mode == "install" {
            runtime_keys.extend_from_slice(&[
                "GLOBAL_S3_BUCKET",
                "STORAGE_TENANT_ID",
                "SITE_URL",
                "API_EXTERNAL_URL",
            ]);
        }
        payload.insert(
            "runtime".to_owned(),
            pick_fields(input.get("runtime"), &runtime_keys),
        );
        for key in ["publishable", "installation_id", "edition", "portal_origin"] {
            if let Some(v) = input.get(key) {
                payload.insert(key.to_owned(), v.clone());
            }
        }
    } else {
        return Err(CliError::new("academy_plan_invalid"));
    }

    let result = academy_plan("--academy-target", &Value::Object(payload)).await?;
    let valid = if mode == "database" {
        result
            .get("project")
            .and_then(Value::as_str)
            .is_some_and(|p| {
                p.strip_prefix("academy-").is_some_and(|hex| {
                    hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit())
                })
            })
    } else {
        result.get("ok").and_then(Value::as_bool) == Some(true)
    };
    if !valid {
        return Err(CliError::new("academy_plan_invalid"));
    }
    Ok(result)
}

/// Validate a 40-char lowercase SHA-1 commit hash.
pub fn is_lower_commit(value: &str) -> bool {
    luminovia_backend::hex::is_lower_hex(value, 40)
}

/// Validate expected target binding fields (`installation_id`, `edition`, `release_commit`).
pub fn validate_expected_binding(
    installation_id: &str,
    edition: &str,
    release_commit: &str,
) -> Result<(), CliError> {
    if !is_canonical_uuid(installation_id)
        || !is_valid_edition(edition)
        || !is_lower_commit(release_commit)
    {
        return Err(CliError::new("academy_licence_binding"));
    }
    Ok(())
}

pub async fn run_academy_mail_profile_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --academy-mail-profile [--overlay] [--relative]");
        return ExitCode::SUCCESS;
    }
    let overlay = args.iter().any(|a| a == "--overlay");
    let relative = args.iter().any(|a| a == "--relative");
    if args.iter().any(|a| a != "--overlay" && a != "--relative") {
        eprintln!("academy_mail_profile_invalid");
        return ExitCode::FAILURE;
    }
    let res: Result<Value, CliError> = (|| {
        let bytes = read_bounded_stdin(1024 * 1024)?;
        let env: BTreeMap<String, String> = if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            std::env::vars().collect()
        } else {
            serde_json::from_slice(&bytes)
                .map_err(|_| CliError::new("academy_mail_profile_invalid"))?
        };
        if overlay {
            Ok(json!(academy_mail_overlay(&env, relative)?))
        } else {
            Ok(json!(academy_mail_profile(&env)?))
        }
    })();
    match res {
        Ok(val) => {
            println!("{val}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

pub async fn run_academy_target_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --academy-target");
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("academy_plan_invalid");
        return ExitCode::FAILURE;
    }
    let res: Result<Value, CliError> = async {
        let bytes = read_bounded_stdin(256 * 1024)?;
        let input: Value =
            serde_json::from_slice(&bytes).map_err(|_| CliError::new("academy_plan_invalid"))?;
        academy_target(&input).await
    }
    .await;
    match res {
        Ok(val) => {
            println!("{val}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_profile_handles_absent_valid_and_invalid_profiles() {
        let empty = BTreeMap::new();
        assert_eq!(academy_mail_profile(&empty).unwrap(), None);
        assert_eq!(
            academy_mail_overlay(&empty, true).unwrap(),
            Vec::<String>::new()
        );

        let valid = BTreeMap::from([
            (
                "ACADEMY_MAIL_SOCKET_DIR".to_owned(),
                "/run/academy//socket/".to_owned(),
            ),
            (
                "ACADEMY_MAIL_CREDENTIAL_DIR".to_owned(),
                "/etc/academy/creds".to_owned(),
            ),
            (
                "ACADEMY_MAIL_BINARY_DIR".to_owned(),
                "/opt/academy/bin".to_owned(),
            ),
            ("ACADEMY_MAIL_WORKER_UID".to_owned(), "10021".to_owned()),
            ("ACADEMY_MAIL_WORKER_GID".to_owned(), "10022".to_owned()),
        ]);
        assert_eq!(
            academy_mail_profile(&valid).unwrap(),
            Some(AcademyMailProfile {
                socket: "/run/academy/socket".to_owned(),
                credentials: "/etc/academy/creds".to_owned(),
                binaries: "/opt/academy/bin".to_owned(),
            })
        );
        assert_eq!(
            academy_mail_overlay(&valid, true).unwrap(),
            vec!["-f", "deploy/academy/compose.native-mail.yml"]
        );

        let mut partial = valid.clone();
        partial.remove("ACADEMY_MAIL_WORKER_GID");
        assert!(academy_mail_profile(&partial).is_err());

        for bad_dir in [
            "relative/path",
            "/",
            "/run/../etc",
            "/run/$HOME",
            "/run/a\\b",
            "/run/a\n",
        ] {
            let mut bad = valid.clone();
            bad.insert("ACADEMY_MAIL_SOCKET_DIR".to_owned(), bad_dir.to_owned());
            assert!(academy_mail_profile(&bad).is_err(), "dir={bad_dir:?}");
        }

        for bad_id in ["0", "01", "4294967295", "abc", "-1"] {
            let mut bad = valid.clone();
            bad.insert("ACADEMY_MAIL_WORKER_UID".to_owned(), bad_id.to_owned());
            assert!(academy_mail_profile(&bad).is_err(), "id={bad_id:?}");
        }
    }
}
