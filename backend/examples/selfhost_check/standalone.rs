//! Exercise the package renderer and installed verifier together. A Deno
//! profile switch on the source tree is not a standalone release.
use super::{Check, artifact, compose, gateway_mount, render_stack};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn invoke(bin: &Path, args: &[&str], input: &[u8]) -> Check<Vec<u8>> {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "could not launch native verifier")?;
    let sent = child
        .stdin
        .take()
        .ok_or("missing verification input")?
        .write_all(input);
    let output = child
        .wait_with_output()
        .map_err(|_| "could not collect native proof")?;
    if sent.is_err() || !output.status.success() {
        return Err("standalone release verification failed");
    }
    Ok(output.stdout)
}

fn check_mounts(db: &Value, base: &Value, sources: &BTreeSet<String>) -> Check<()> {
    // The unexpanded base was checked against the exact release mount policy.
    // In the effective overlay each selected file must retain that destination.
    let mut remaining = sources.clone();
    let original = base["volumes"].as_array().ok_or("missing source mounts")?;
    for mount in db["volumes"].as_array().ok_or("missing database volumes")? {
        let target = mount["target"].as_str().ok_or("missing volume target")?;
        if !target.starts_with("/docker-entrypoint-initdb.d") {
            continue;
        }
        let source = mount["source"]
            .as_str()
            .ok_or("missing initializer source")?;
        if mount["type"] != "bind"
            || !remaining.remove(source)
            || !original
                .iter()
                .any(|entry| entry["source"] == source && entry["target"] == target)
        {
            return Err("unreviewed or duplicate standalone initializer");
        }
    }
    if !remaining.is_empty() {
        return Err("standalone initializer missing");
    }
    Ok(())
}

pub(super) fn check(bin: &Path, here: &Path, env: &Path, dir: &Path, legacy: &Value) -> Check<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("missing repository root")?;
    let planner = artifact(
        &root.join("scripts/revamp/migration-history"),
        "migration-history",
        &[],
    )?;
    let templates = root.join("backend/src/bin/maintenance");
    let file = |p: &Path| fs::read_to_string(p).map_err(|_| "missing standalone template");
    let inputs = [
        file(&here.join("compose.yml"))?,
        file(&templates.join("native-relay.yml"))?,
        file(&templates.join("native-health.yml"))?,
    ];
    let plan = invoke(
        &planner,
        &["compose", "5"],
        &serde_json::to_vec(&inputs).map_err(|_| "invalid templates")?,
    )?;
    let proof = invoke(bin, &["--verify-native-compose"], &plan)?;
    let gateway = templates.join("native-gateway.yml");
    let admin = templates.join("native-mail-admin.yml");
    let digest = |p: &Path| {
        file(p).map(|s| luminovia_backend::hex::encode_lower(&Sha256::digest(s.as_bytes())))
    };
    let expected = format!(
        "native-compose-v1 {} {}\n",
        digest(&gateway)?,
        digest(&admin)?
    );
    if proof != expected.as_bytes() {
        return Err("standalone overlay digests differ");
    }

    let scripts: Value = serde_json::from_slice(&invoke(
        &planner,
        &["release-bootstrap", super::text(root)?, "5"],
        &[],
    )?)
    .map_err(|_| "invalid bootstrap inventory")?;
    let sources: BTreeSet<_> = scripts
        .as_object()
        .ok_or("missing bootstrap map")?
        .keys()
        .map(|path| root.join(path).to_string_lossy().into_owned())
        .collect();
    if sources.is_empty() {
        return Err("empty bootstrap inventory");
    }

    let standalone = dir.join("standalone.yml");
    fs::write(&standalone, plan).map_err(|_| "cannot stage standalone plan")?;
    // The generator has already passed mode, opt-in and non-overwrite checks.
    // Append only fictional identifiers to its private temporary file.
    const SETTINGS: &str = concat!(
        "\nPORTAL_RUST_STORAGE_ONLY=1\n",
        "PORTAL_RUST_MAIL_GID=11001\n",
        "PORTAL_RUST_REMOVAL_GID=11002\n",
        "PORTAL_RUST_REMOVAL_UID=10002\n",
        "PORTAL_RUST_INSTALLATION_ID=00000000-0000-4000-8000-000000000001\n",
    );
    fs::OpenOptions::new()
        .append(true)
        .open(env)
        .and_then(|mut file| file.write_all(SETTINGS.as_bytes()))
        .map_err(|_| "cannot stage native settings")?;
    let finance = here
        .parent()
        .ok_or("missing hostinger parent")?
        .join("finance");
    let stack = render_stack(
        here,
        Some(env),
        &[
            &standalone,
            &finance.join("native-removal-auth.yml"),
            &finance.join("native-mail.yml"),
            &admin,
            &gateway,
            &finance.join("native-database.yml"),
        ],
    )?;
    gateway_mount(here, &stack)?;
    let services = stack["services"]
        .as_object()
        .ok_or("missing standalone services")?;
    let mut expected = legacy["services"]
        .as_object()
        .ok_or("missing original services")?
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    expected.insert("mail-relay");
    expected.insert("removal-auth");
    if services.keys().map(String::as_str).collect::<BTreeSet<_>>() != expected {
        return Err("unexpected standalone service set");
    }
    let db = &services["db"];
    check_mounts(db, &legacy["services"]["db"], &sources)?;
    let relay = &services["mail-relay"];
    if relay["entrypoint"] != serde_json::json!(["/app/luminovia-worker"])
        || relay["command"] != serde_json::json!(["--mail-relay"])
        || relay["environment"]["PORTAL_RUST_MAIL_WORKER"] != "1"
        || relay["environment"]["PORTAL_RUST_MAIL_ADMIN_INGRESS"] != "1"
        || relay["environment"]["PORTAL_MAIL_RELAY_SERVICE_KEY"] != ""
        || relay["read_only"] != true
        || relay["network_mode"] != "service:auth"
        || services["removal-auth"]["entrypoint"]
            != serde_json::json!(["/app/luminovia-removal-auth"])
        || db["environment"]["PORTAL_RUST_STORAGE_ONLY"] != "1"
    {
        return Err("standalone worker settings mismatch");
    }
    let health = db["healthcheck"]["test"].to_string();
    if !health.contains("pg_isready")
        || health.contains("psql")
        || health.contains("maintenance.schedule")
    {
        return Err("standalone scheduler healthcheck mismatch");
    }
    for service in services.values() {
        if service["ports"]
            .as_array()
            .is_some_and(|ports| ports.iter().any(|port| port["host_ip"] != "127.0.0.1"))
        {
            return Err("public standalone service port");
        }
    }
    compose::auth(&services["auth"]["environment"], false, false)
}

#[test]
fn rejects_missing_extra_or_duplicate_bootstrap_sources() {
    use serde_json::json;
    let expected = BTreeSet::from(["/fixture/one".to_owned()]);
    let mount = json!({"type":"bind","source":"/fixture/one","target":"/docker-entrypoint-initdb.d/migrations/one"});
    let base = json!({"volumes":[mount]});
    let valid = |list: Value| check_mounts(&json!({"volumes":list}), &base, &expected).is_ok();
    assert!(valid(json!([mount])));
    assert!(!valid(json!([])));
    assert!(!valid(json!([mount, mount])));
    let mut other = mount.clone();
    other["source"] = json!("/other");
    assert!(!valid(json!([mount, other])));
    other["source"] = mount["source"].clone();
    other["target"] = json!("/docker-entrypoint-initdb.d/early");
    assert!(!valid(json!([other])));
}
