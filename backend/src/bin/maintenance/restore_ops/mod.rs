//! Native hostinger backup verification, complete encrypted restore drill,
//! PostgreSQL recovery witness checks, and database-only PITR rehearsal.
pub(crate) mod backup;
pub(crate) mod pitr;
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
