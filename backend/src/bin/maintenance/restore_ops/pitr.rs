//! Database-only point-in-time recovery (PITR) rehearsal in an isolated networkless container.
use super::backup::{CANDIDATE_DATABASE_IMAGE, CommandOptions, collect_command, random_uuid_v4};
use luminovia_backend::hex::is_lower_hex;
use serde_json::Value;
use std::{path::Path, time::Duration};

pub(crate) const REPLAY_FIXTURE_IMAGE: &str = "luminovia-pg-replay:17.12";
pub(crate) const PITR_LABEL: &str = "org.luminovia.portal.pitr-rehearsal";

pub(crate) use super::restore_check::restore_dao::PITR_REHEARSAL_SCRIPT;

pub(crate) fn select_pitr_image(requested: Option<&str>) -> Result<&str, String> {
    let image = requested.unwrap_or(CANDIDATE_DATABASE_IMAGE);
    if image != CANDIDATE_DATABASE_IMAGE && image != REPLAY_FIXTURE_IMAGE {
        return Err(
            "Use the pinned recovery image or the isolated 17.12 replay fixture.".to_string(),
        );
    }
    Ok(image)
}

pub(crate) fn is_valid_image_id(image_id: &str) -> bool {
    image_id
        .strip_prefix("sha256:")
        .is_some_and(|hex| is_lower_hex(hex, 64))
}

pub(crate) fn is_valid_container_id(container_id: &str) -> bool {
    is_lower_hex(container_id, 64)
}

pub(crate) fn is_valid_recovery_target_utc(target: &str) -> bool {
    let bytes = target.as_bytes();
    if bytes.len() != 32 {
        return false;
    }
    let digit_positions = [
        0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18, 20, 21, 22, 23, 24, 25,
    ];
    if !digit_positions.iter().all(|&i| bytes[i].is_ascii_digit()) {
        return false;
    }
    bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'.'
        && &target[26..] == "+00:00"
}

pub(crate) fn build_pitr_docker_run_args(name: &str, owner: &str, image_id: &str) -> Vec<String> {
    vec![
        "run".into(),
        "--rm".into(),
        "--pull=never".into(),
        "--name".into(),
        name.into(),
        "--label".into(),
        format!("{PITR_LABEL}={owner}"),
        "--network".into(),
        "none".into(),
        "--read-only".into(),
        "--init".into(),
        "--memory".into(),
        "512m".into(),
        "--pids-limit".into(),
        "64".into(),
        "--cap-drop".into(),
        "ALL".into(),
        "--security-opt".into(),
        "no-new-privileges".into(),
        "--tmpfs".into(),
        "/pitr:rw,nosuid,nodev,noexec,size=384m,mode=1777".into(),
        "--user".into(),
        "postgres".into(),
        "--entrypoint".into(),
        "/usr/bin/timeout".into(),
        "-i".into(),
        image_id.into(),
        "-s".into(),
        "TERM".into(),
        "-k".into(),
        "5".into(),
        "125".into(),
        "/bin/sh".into(),
        "-s".into(),
    ]
}

pub(crate) fn validate_pitr_evidence(evidence: &Value, image: &str) -> Result<(), String> {
    if evidence.get("status").and_then(Value::as_str) != Some("passed")
        || evidence.get("scope").and_then(Value::as_str) != Some("database_only")
        || evidence
            .get("filesystemReconciled")
            .and_then(Value::as_bool)
            != Some(false)
        || evidence.get("baseBackupVerified").and_then(Value::as_bool) != Some(true)
        || evidence
            .get("postBackupCommitReplayed")
            .and_then(Value::as_bool)
            != Some(true)
        || evidence
            .get("laterTransactionExcluded")
            .and_then(Value::as_bool)
            != Some(true)
        || evidence.get("promotedAfterTarget").and_then(Value::as_bool) != Some(true)
    {
        return Err("PITR rehearsal evidence failed boolean/scope invariants.".to_string());
    }

    let archived = evidence
        .get("archivedWalSegments")
        .and_then(Value::as_u64)
        .ok_or_else(|| "PITR rehearsal archivedWalSegments missing.".to_string())?;
    if archived < 2 {
        return Err("PITR rehearsal requires at least 2 archived WAL segments.".to_string());
    }

    let target = evidence
        .get("recoveryTargetUtc")
        .and_then(Value::as_str)
        .ok_or_else(|| "PITR rehearsal recoveryTargetUtc missing.".to_string())?;
    if !is_valid_recovery_target_utc(target) {
        return Err("PITR rehearsal recoveryTargetUtc has invalid format.".to_string());
    }

    if image == REPLAY_FIXTURE_IMAGE
        && evidence.get("serverVersionNum").and_then(Value::as_u64) != Some(170012)
    {
        return Err("PITR replay fixture serverVersionNum must equal 170012.".to_string());
    }

    Ok(())
}

pub(crate) async fn run_pitr_rehearsal(requested_image: Option<&str>) -> Result<Value, String> {
    let image = select_pitr_image(requested_image)?;
    let owner = random_uuid_v4()?;
    let name = format!("luminovia-pitr-{owner}");
    let docker = Path::new("docker");

    let image_id = collect_command(
        docker,
        &["image", "inspect", "--format", "{{.Id}}", image],
        CommandOptions {
            timeout: Duration::from_secs(15),
            max_stdout_bytes: 64 * 1024,
            ..CommandOptions::default()
        },
    )
    .await?;
    if !is_valid_image_id(&image_id) {
        return Err("PITR image ID must be a canonical sha256 digest.".to_string());
    }

    let run_args = build_pitr_docker_run_args(&name, &owner, &image_id);
    let run_arg_refs: Vec<&str> = run_args.iter().map(String::as_str).collect();
    let run_result = collect_command(
        docker,
        &run_arg_refs,
        CommandOptions {
            input: Some(PITR_REHEARSAL_SCRIPT.as_bytes().to_vec()),
            timeout: Duration::from_secs(145),
            max_stdout_bytes: 64 * 1024,
            ..CommandOptions::default()
        },
    )
    .await;

    let name_filter = format!("name=^/{name}$");
    let label_filter = format!("label={PITR_LABEL}={owner}");
    let leftover = collect_command(
        docker,
        &[
            "container",
            "ls",
            "--all",
            "--no-trunc",
            "--format",
            "{{.ID}}",
            "--filter",
            &name_filter,
            "--filter",
            &label_filter,
        ],
        CommandOptions {
            timeout: Duration::from_secs(15),
            max_stdout_bytes: 64 * 1024,
            ..CommandOptions::default()
        },
    )
    .await
    .unwrap_or_default();
    if !leftover.is_empty() {
        if !is_valid_container_id(&leftover) {
            return Err("Unexpected leftover PITR container identifier format.".to_string());
        }
        let _ = collect_command(
            docker,
            &["container", "rm", "--force", &leftover],
            CommandOptions {
                timeout: Duration::from_secs(15),
                ..CommandOptions::default()
            },
        )
        .await;
    }

    let stdout = run_result?;
    let mut evidence: Value = serde_json::from_str(&stdout)
        .map_err(|_| "PITR rehearsal output was not valid JSON.".to_string())?;
    validate_pitr_evidence(&evidence, image)?;

    let image_mode = if image == REPLAY_FIXTURE_IMAGE {
        "local_replay_fixture"
    } else {
        "pinned_recovery_image"
    };
    if let Some(obj) = evidence.as_object_mut() {
        obj.insert(
            "imageMode".to_string(),
            Value::String(image_mode.to_string()),
        );
        obj.insert("imageId".to_string(), Value::String(image_id));
    }
    Ok(evidence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pitr_image_selection_only_allows_candidate_or_replay_fixture() {
        assert_eq!(select_pitr_image(None).unwrap(), CANDIDATE_DATABASE_IMAGE);
        assert_eq!(
            select_pitr_image(Some(CANDIDATE_DATABASE_IMAGE)).unwrap(),
            CANDIDATE_DATABASE_IMAGE
        );
        assert_eq!(
            select_pitr_image(Some(REPLAY_FIXTURE_IMAGE)).unwrap(),
            REPLAY_FIXTURE_IMAGE
        );
        assert!(select_pitr_image(Some("supabase/postgres:latest")).is_err());
        assert!(select_pitr_image(Some("postgres:17")).is_err());
    }

    #[test]
    fn pitr_docker_run_args_enforce_networkless_readonly_bounded_container() {
        let image_id = format!("sha256:{}", "a".repeat(64));
        assert!(is_valid_image_id(&image_id));
        assert!(!is_valid_image_id("sha256:ABCD"));
        assert!(!is_valid_image_id("postgres:17"));

        let args = build_pitr_docker_run_args("luminovia-pitr-123", "123", &image_id);
        for required in [
            "--rm",
            "--pull=never",
            "--network",
            "none",
            "--read-only",
            "--init",
            "--memory",
            "512m",
            "--pids-limit",
            "64",
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "/pitr:rw,nosuid,nodev,noexec,size=384m,mode=1777",
            "postgres",
            "/usr/bin/timeout",
        ] {
            assert!(args.iter().any(|a| a == required), "missing arg {required}");
        }
        assert!(args.contains(&format!("{PITR_LABEL}=123")));
    }

    #[test]
    fn pitr_rehearsal_script_preserves_wal_archive_and_target_recovery_invariants() {
        for snippet in [
            "umask 077",
            "track_commit_timestamp = on",
            "wal_level = replica",
            "archive_mode = on",
            "--wal-method=none",
            "--manifest-checksums=SHA256",
            "pg_verifybackup --wal-directory=\"$archive\" \"$base\"",
            "recovery_target_inclusive = true",
            "recovery_target_action = promote",
        ] {
            assert!(
                PITR_REHEARSAL_SCRIPT.contains(snippet),
                "missing PITR invariant {snippet}"
            );
        }
    }

    #[test]
    fn pitr_evidence_validation_requires_all_assertions() {
        let valid = json!({
            "status": "passed",
            "scope": "database_only",
            "serverVersionNum": 170012,
            "recoveryTargetUtc": "2026-12-17T12:34:56.123456+00:00",
            "archivedWalSegments": 2,
            "baseBackupVerified": true,
            "postBackupCommitReplayed": true,
            "laterTransactionExcluded": true,
            "promotedAfterTarget": true,
            "filesystemReconciled": false,
        });
        validate_pitr_evidence(&valid, REPLAY_FIXTURE_IMAGE).unwrap();
        validate_pitr_evidence(&valid, CANDIDATE_DATABASE_IMAGE).unwrap();

        let mutations: Vec<(&str, Value)> = vec![
            ("status", json!("failed")),
            ("scope", json!("full")),
            ("filesystemReconciled", json!(true)),
            ("baseBackupVerified", json!(false)),
            ("postBackupCommitReplayed", json!(false)),
            ("laterTransactionExcluded", json!(false)),
            ("promotedAfterTarget", json!(false)),
            ("archivedWalSegments", json!(1)),
            ("recoveryTargetUtc", json!("2026-12-17T12:34:56Z")),
        ];
        for (field, val) in mutations {
            let mut mutated = valid.clone();
            mutated[field] = val;
            assert!(
                validate_pitr_evidence(&mutated, CANDIDATE_DATABASE_IMAGE).is_err(),
                "field {field} mutation should fail"
            );
        }

        let mut wrong_ver = valid.clone();
        wrong_ver["serverVersionNum"] = json!(170006);
        assert!(validate_pitr_evidence(&wrong_ver, REPLAY_FIXTURE_IMAGE).is_err());
        assert!(validate_pitr_evidence(&wrong_ver, CANDIDATE_DATABASE_IMAGE).is_ok());
    }

    #[test]
    fn pitr_leftover_container_id_validation() {
        assert!(is_valid_container_id(&"0123456789abcdef".repeat(4)));
        assert!(!is_valid_container_id(&"0123456789ABCDEF".repeat(4)));
        assert!(!is_valid_container_id("luminovia-pitr-1"));
    }
}
