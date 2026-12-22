//! Native hostinger backup verification, complete encrypted restore drill,
//! PostgreSQL recovery witness checks, and database-only PITR rehearsal.
pub(crate) mod backup;
pub(crate) mod pitr {
    //! Database-only point-in-time recovery (PITR) rehearsal in an isolated networkless container.
    use super::backup::{
        CANDIDATE_DATABASE_IMAGE, CommandOptions, collect_command, random_uuid_v4,
    };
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

    pub(crate) fn build_pitr_docker_run_args(
        name: &str,
        owner: &str,
        image_id: &str,
    ) -> Vec<String> {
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
}
pub(crate) mod restore_check;
pub(crate) mod restore_complete;
pub(crate) mod witness;

use backup::resolve_migration_planner;
use restore_complete::RestoreCompleteOptions;
use serde_json::Value;
use std::{ffi::OsString, path::PathBuf};

const USAGE: &str = "usage: restore-ops [complete] --backup DIR --identity FILE [--age PATH] [--report FILE] [--manifest-sha256 SHA256] [--image IMAGE] [--credential-ledger FILE] | check --backup DIR [--backup-root DIR] [--candidate-image IMAGE] | inspect --backup DIR [--backup-root DIR] | verify-image --image IMAGE --catalog FILE | pitr-rehearsal [--image IMAGE]";

#[derive(Debug, PartialEq, Eq)]
enum CommandAction {
    Complete {
        backup: PathBuf,
        identity: PathBuf,
        age: String,
        report: Option<PathBuf>,
        manifest_sha256: Option<String>,
        image: Option<String>,
        credential_ledger: Option<PathBuf>,
    },
    Check {
        backup: PathBuf,
        backup_root: Option<PathBuf>,
        candidate_image: Option<String>,
    },
    Inspect {
        backup: PathBuf,
        backup_root: Option<PathBuf>,
    },
    VerifyImage {
        image: String,
        catalog: PathBuf,
    },
    PitrRehearsal {
        image: Option<String>,
    },
}

fn next_string(args: &[OsString], idx: &mut usize) -> Result<String, String> {
    let val = args.get(*idx + 1).ok_or_else(|| USAGE.to_string())?;
    *idx += 2;
    val.to_str()
        .map(str::to_owned)
        .ok_or_else(|| USAGE.to_string())
}

fn next_path(args: &[OsString], idx: &mut usize) -> Result<PathBuf, String> {
    let val = args.get(*idx + 1).ok_or_else(|| USAGE.to_string())?;
    *idx += 2;
    Ok(PathBuf::from(val))
}

fn parse_complete_args(args: &[OsString]) -> Result<CommandAction, String> {
    let mut backup: Option<PathBuf> = None;
    let mut identity: Option<PathBuf> = None;
    let mut age = "age".to_string();
    let mut report: Option<PathBuf> = None;
    let mut manifest_sha256: Option<String> = None;
    let mut image: Option<String> = None;
    let mut credential_ledger: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].to_str().ok_or_else(|| USAGE.to_string())?;
        match flag {
            "--backup" => backup = Some(next_path(args, &mut i)?),
            "--identity" => identity = Some(next_path(args, &mut i)?),
            "--age" => age = next_string(args, &mut i)?,
            "--report" => report = Some(next_path(args, &mut i)?),
            "--manifest-sha256" => manifest_sha256 = Some(next_string(args, &mut i)?),
            "--image" => image = Some(next_string(args, &mut i)?),
            "--credential-ledger" => credential_ledger = Some(next_path(args, &mut i)?),
            _ => return Err(USAGE.to_string()),
        }
    }

    let (Some(backup), Some(identity)) = (backup, identity) else {
        return Err(USAGE.to_string());
    };
    Ok(CommandAction::Complete {
        backup,
        identity,
        age,
        report,
        manifest_sha256,
        image,
        credential_ledger,
    })
}

fn parse_args(args: &[OsString]) -> Result<CommandAction, String> {
    let Some(first) = args.first().and_then(|s| s.to_str()) else {
        return Err(USAGE.to_string());
    };

    if first == "complete" {
        return parse_complete_args(&args[1..]);
    }
    if first.starts_with("--") {
        return parse_complete_args(args);
    }

    match first {
        "check" => {
            let mut backup: Option<PathBuf> = None;
            let mut backup_root: Option<PathBuf> = None;
            let mut candidate_image: Option<String> = None;
            let mut i = 1;
            while i < args.len() {
                let flag = args[i].to_str().ok_or_else(|| USAGE.to_string())?;
                match flag {
                    "--backup" => backup = Some(next_path(args, &mut i)?),
                    "--backup-root" => backup_root = Some(next_path(args, &mut i)?),
                    "--candidate-image" => candidate_image = Some(next_string(args, &mut i)?),
                    _ => return Err(USAGE.to_string()),
                }
            }
            let backup = backup.ok_or_else(|| USAGE.to_string())?;
            Ok(CommandAction::Check {
                backup,
                backup_root,
                candidate_image,
            })
        }
        "inspect" => {
            let mut backup: Option<PathBuf> = None;
            let mut backup_root: Option<PathBuf> = None;
            let mut i = 1;
            while i < args.len() {
                let flag = args[i].to_str().ok_or_else(|| USAGE.to_string())?;
                match flag {
                    "--backup" => backup = Some(next_path(args, &mut i)?),
                    "--backup-root" => backup_root = Some(next_path(args, &mut i)?),
                    _ => return Err(USAGE.to_string()),
                }
            }
            let backup = backup.ok_or_else(|| USAGE.to_string())?;
            Ok(CommandAction::Inspect {
                backup,
                backup_root,
            })
        }
        "verify-image" => {
            let mut image: Option<String> = None;
            let mut catalog: Option<PathBuf> = None;
            let mut i = 1;
            while i < args.len() {
                let flag = args[i].to_str().ok_or_else(|| USAGE.to_string())?;
                match flag {
                    "--image" => image = Some(next_string(args, &mut i)?),
                    "--catalog" => catalog = Some(next_path(args, &mut i)?),
                    _ => return Err(USAGE.to_string()),
                }
            }
            Ok(CommandAction::VerifyImage {
                image: image.ok_or_else(|| USAGE.to_string())?,
                catalog: catalog.ok_or_else(|| USAGE.to_string())?,
            })
        }
        "pitr-rehearsal" => {
            let mut image: Option<String> = None;
            let mut i = 1;
            while i < args.len() {
                let flag = args[i].to_str().ok_or_else(|| USAGE.to_string())?;
                match flag {
                    "--image" => image = Some(next_string(args, &mut i)?),
                    _ => return Err(USAGE.to_string()),
                }
            }
            Ok(CommandAction::PitrRehearsal { image })
        }
        _ => Err(USAGE.to_string()),
    }
}

fn default_repo_and_backup_root() -> Result<(PathBuf, PathBuf), String> {
    let cwd =
        std::env::current_dir().map_err(|_| "Cannot resolve current directory.".to_string())?;
    let backup_root = cwd.join(".local/hostinger/backups");
    Ok((cwd, backup_root))
}

/// Entrypoint for `luminovia-maintenance` restore operations.
pub(crate) async fn run(args: &[std::ffi::OsString]) -> Result<(), String> {
    let action = parse_args(args)?;
    let installed_reader = std::env::var("LUMINOVIA_INSTALLED_READER").as_deref() == Ok("1");

    match action {
        CommandAction::Complete {
            backup,
            identity,
            age,
            report,
            manifest_sha256,
            image,
            credential_ledger,
        } => {
            let mut opts = RestoreCompleteOptions::new(backup, identity);
            opts.age = age;
            opts.report = report;
            opts.manifest_sha256 = manifest_sha256;
            opts.image = image;
            opts.credential_ledger = credential_ledger;
            match restore_complete::restore_complete(opts).await {
                Ok(result) => {
                    let databases = result["databases"].as_u64().unwrap_or(0);
                    let files = result["files"].as_u64().unwrap_or(0);
                    println!(
                        "PASS complete encrypted recovery: {databases} databases, exact password-bearing roles/permissions and {files} restored file/config hashes; owned isolated resources cleaned, secrets withheld."
                    );
                    Ok(())
                }
                Err(_) => Err(
                    "Complete encrypted recovery did not pass; private diagnostics withheld."
                        .to_string(),
                ),
            }
        }
        CommandAction::Check {
            backup,
            backup_root,
            candidate_image,
        } => {
            let (repo, default_root) = default_repo_and_backup_root()?;
            let root = backup_root.unwrap_or(default_root);
            let planner = resolve_migration_planner(Some(&repo), installed_reader, None)?;
            let result = restore_check::restore_check(
                &backup,
                &root,
                &planner,
                &repo,
                candidate_image.as_deref(),
            )
            .await?;
            println!("{result}");
            Ok(())
        }
        CommandAction::Inspect {
            backup,
            backup_root,
        } => {
            let (repo, default_root) = default_repo_and_backup_root()?;
            let root = backup_root.unwrap_or(default_root);
            let planner = resolve_migration_planner(Some(&repo), installed_reader, None)?;
            let (actual, manifest) =
                restore_check::inspect_backup(&backup, &root, &planner).await?;
            println!(
                "{}",
                serde_json::json!({
                    "directory": actual.to_string_lossy(),
                    "format": manifest["format"],
                    "status": manifest["status"],
                    "objects": manifest["objects"],
                })
            );
            Ok(())
        }
        CommandAction::VerifyImage { image, catalog } => {
            let bytes =
                restore_check::read_bounded_operator_file(&catalog, 16 * 1024 * 1024, false)?;
            let parsed: Value = serde_json::from_slice(&bytes)
                .map_err(|_| "Catalog JSON is invalid.".to_string())?;
            let verified = witness::validate_recovery_image_witness(&image, &parsed)?;
            println!("verified: {verified}");
            Ok(())
        }
        CommandAction::PitrRehearsal { image } => {
            let env_image = std::env::var("PITR_REHEARSAL_IMAGE").ok();
            let requested = image.as_deref().or(env_image.as_deref());
            let evidence = pitr::run_pitr_rehearsal(requested).await?;
            println!("{evidence}");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_complete_subcommand_and_legacy_flag_form() {
        let legacy: Vec<OsString> = [
            "--backup",
            "/tmp/b",
            "--identity",
            "/tmp/id.agekey",
            "--age",
            "/usr/bin/age",
            "--report",
            "/tmp/r.json",
            "--manifest-sha256",
            "abcd",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        assert_eq!(
            parse_args(&legacy).unwrap(),
            CommandAction::Complete {
                backup: PathBuf::from("/tmp/b"),
                identity: PathBuf::from("/tmp/id.agekey"),
                age: "/usr/bin/age".to_string(),
                report: Some(PathBuf::from("/tmp/r.json")),
                manifest_sha256: Some("abcd".to_string()),
                image: None,
                credential_ledger: None,
            }
        );

        let explicit: Vec<OsString> = ["complete", "--backup", "/tmp/b", "--identity", "/tmp/id"]
            .into_iter()
            .map(OsString::from)
            .collect();
        assert_eq!(
            parse_args(&explicit).unwrap(),
            CommandAction::Complete {
                backup: PathBuf::from("/tmp/b"),
                identity: PathBuf::from("/tmp/id"),
                age: "age".to_string(),
                report: None,
                manifest_sha256: None,
                image: None,
                credential_ledger: None,
            }
        );
    }

    #[test]
    fn rejects_missing_required_flags_and_unknown_subcommands() {
        for bad in [
            vec![],
            vec!["--backup", "/tmp/b"],
            vec!["--unknown", "x"],
            vec!["check"],
            vec!["inspect"],
            vec!["verify-image", "--image", "x"],
            vec!["unknown-subcommand"],
        ] {
            let os: Vec<OsString> = bad.into_iter().map(OsString::from).collect();
            assert!(parse_args(&os).is_err());
        }
    }

    #[test]
    fn parses_pitr_check_inspect_and_verify_image_commands() {
        let pitr_args: Vec<OsString> = ["pitr-rehearsal", "--image", pitr::REPLAY_FIXTURE_IMAGE]
            .into_iter()
            .map(OsString::from)
            .collect();
        assert_eq!(
            parse_args(&pitr_args).unwrap(),
            CommandAction::PitrRehearsal {
                image: Some(pitr::REPLAY_FIXTURE_IMAGE.to_string()),
            }
        );

        let check_args: Vec<OsString> = [
            "check",
            "--backup",
            "/var/backups/dev",
            "--candidate-image",
            backup::CANDIDATE_DATABASE_IMAGE,
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        assert_eq!(
            parse_args(&check_args).unwrap(),
            CommandAction::Check {
                backup: PathBuf::from("/var/backups/dev"),
                backup_root: None,
                candidate_image: Some(backup::CANDIDATE_DATABASE_IMAGE.to_string()),
            }
        );
    }

    #[tokio::test]
    async fn run_verify_image_subcommand_accepts_valid_witness_file() {
        let tmp = tempfile::tempdir().unwrap();
        let catalog_path = tmp.path().join("catalog.json");
        let target = format!("supabase/postgres:17.13.0.000@sha256:{}", "a".repeat(64));
        let source = format!("supabase/postgres:17.12.0.000@sha256:{}", "b".repeat(64));
        let first = serde_json::json!({
            "path": "supabase/migrations/20260101000000_first.sql",
            "sha256": luminovia_backend::hex::sha256_hex(b"first SQL"),
        });
        let wire = serde_json::to_string(&vec![&first]).unwrap();
        let proof = serde_json::json!({
            "schemaVersion": 1,
            "postgresMajor": 17,
            "requiresLiveDataPreflight": true,
            "sourceCommit": "c".repeat(40),
            "sourceImage": source,
            "targetImage": target,
            "migrationInventory": [first],
            "migrationInventorySha256": luminovia_backend::hex::sha256_hex(wire.as_bytes()),
            "validation": {
                "kind": "isolated-selfhost-upgrade-fixture",
                "passed": true,
                "migrationSourcesExact": true,
                "existingCredentialsAndFileExact": true,
                "roleAndMembershipExact": true,
            },
        });
        let proof_text = serde_json::to_string(&proof).unwrap();
        let proof_path =
            "opt/luminovia-portal/source/deploy/hostinger/selfhost/postgres-candidate-proof.json";
        let image_id = format!("sha256:{}", "d".repeat(64));
        let target_digest = target.split('@').nth(1).unwrap();
        let catalog = serde_json::json!({
            "format": "luminovia-complete-backup-v1",
            "image": target,
            "postgresRecoveryEvidence": {
                "format": "luminovia-installed-postgres-recovery-proof-v1",
                "proofPath": proof_path,
                "proofText": proof_text,
                "proofSha256": luminovia_backend::hex::sha256_hex(proof_text.as_bytes()),
                "appliedMigrationInventory": [first],
            },
            "files": [
                {
                    "path": proof_path,
                    "type": "file",
                    "sha256": luminovia_backend::hex::sha256_hex(proof_text.as_bytes()),
                    "bytes": proof_text.len(),
                },
                {
                    "path": "opt/luminovia-portal/source/supabase/migrations/20260101000000_first.sql",
                    "type": "file",
                    "sha256": first["sha256"],
                },
            ],
            "containerConfiguration": [{
                "Name": "/luminovia-supabase-db-1",
                "Image": image_id,
                "State": {"Running": true},
                "Config": {
                    "Image": target,
                    "Labels": {
                        "com.docker.compose.project": "luminovia-supabase",
                        "com.docker.compose.service": "db",
                    },
                },
            }],
            "imageInventory": [{
                "Id": image_id,
                "RepoDigests": [format!("supabase/postgres@{target_digest}")],
            }],
        });
        std::fs::write(&catalog_path, serde_json::to_vec(&catalog).unwrap()).unwrap();

        let args = vec![
            OsString::from("verify-image"),
            OsString::from("--image"),
            OsString::from(&target),
            OsString::from("--catalog"),
            catalog_path.into_os_string(),
        ];
        assert!(run(&args).await.is_ok());
    }
}
