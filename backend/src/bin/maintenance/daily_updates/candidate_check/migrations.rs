//! Candidate migration replay, container verification, and legacy baseline rules.

#[cfg(unix)]
use super::MIGRATION_RESERVE_BYTES;
use super::{
    MIGRATION_BATCH_TIMEOUT_MS, MIGRATION_TRANSACTION_TIMEOUT_MS,
    process::{compose_ps_id, inspect_owned_container, run_sql},
};
use crate::maintenance::daily_updates::{
    MaintenanceQueries, MigrationInventoryReceipt,
    runner::{ProofEnvironment, migration_with_history, verified_journal_count},
};
use luminovia_backend::hex::sha256_hex;
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path, time::Instant};

const ORIGINAL_COURSE_ORIGIN_MIGRATION: &str = "20261124062130_course_run_creation_origin.sql";
const REPAIRED_COURSE_ORIGIN_MIGRATION: &str =
    "20261124072614_protect_course_run_origin_for_service_writes.sql";
const FILE_VALIDATION_MIGRATION: &str = "20261201120000_file_format_validation_only.sql";
const DEFERRED_LEGACY_MIGRATIONS: [&str; 13] = [
    "20261128123500_bound_job_discovery_authorization.sql",
    "20261128123600_include_discovery_status_projection.sql",
    "20261128123700_repair_discovery_scope_status.sql",
    "20261128123800_lecturer_expense_local_dates.sql",
    "20261128123900_dashboard_financial_summary.sql",
    "20261128124000_bound_encrypted_chat_history.sql",
    "20261128124100_notification_defaults_and_scoped_delivery.sql",
    "20261128124200_notification_channel_matrix.sql",
    "20261129024658_enforce_course_takeover_requirements.sql",
    "20261129030244_course_preparation_and_company_platform.sql",
    "20261129044000_course_meeting_response_platform_flag.sql",
    "20261129050000_owner_lecturer_prerequisites.sql",
    "20261130061000_repin_course_content_on_reactivation.sql",
];

/// Resolve the baseline schema without mixing file-validation code and migrations from different revisions.
pub(crate) fn accepted_baseline_migrations(migrations: &[String]) -> Vec<String> {
    if migrations.iter().any(|m| m == FILE_VALIDATION_MIGRATION) {
        return migrations.to_vec();
    }
    if migrations
        .iter()
        .any(|m| DEFERRED_LEGACY_MIGRATIONS.contains(&m.as_str()))
    {
        return migrations
            .iter()
            .filter(|m| !DEFERRED_LEGACY_MIGRATIONS.contains(&m.as_str()))
            .cloned()
            .collect();
    }
    migrations.to_vec()
}

/// Provision fictional records before the exact historical trigger that blocked service-role inserts.
pub(crate) fn baseline_fixture_migrations(migrations: &[String]) -> Result<Vec<String>, String> {
    let accepted = accepted_baseline_migrations(migrations);
    if !accepted
        .iter()
        .any(|m| m == ORIGINAL_COURSE_ORIGIN_MIGRATION)
        || accepted
            .iter()
            .any(|m| m == REPAIRED_COURSE_ORIGIN_MIGRATION)
    {
        return Ok(accepted);
    }
    if accepted.last().map(String::as_str) != Some(ORIGINAL_COURSE_ORIGIN_MIGRATION) {
        return Err(
            "The historical course-origin provisioning exception requires the exact final baseline migration."
                .to_owned(),
        );
    }
    Ok(accepted[..accepted.len() - 1].to_vec())
}

pub(super) fn staged_migration_map(
    scratch: &Path,
    inventory: &MigrationInventoryReceipt,
) -> Result<BTreeMap<String, String>, String> {
    let expected: BTreeMap<String, String> = inventory
        .migration_inventory
        .iter()
        .map(|e| {
            (
                e.path["supabase/migrations/".len()..].to_owned(),
                e.sha256.clone(),
            )
        })
        .collect();
    let mut on_disk: Vec<String> = fs::read_dir(scratch.join("supabase/migrations"))
        .map_err(|e| format!("Failed to read staged migrations: {e}"))?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    on_disk.sort();
    let expected_keys: Vec<String> = expected.keys().cloned().collect();
    if on_disk != expected_keys {
        return Err("Staged migration names differ from the verified inventory.".to_owned());
    }
    Ok(expected)
}

pub(super) struct ReplayParams<'a> {
    pub(super) project: &'a str,
    pub(super) scratch: &'a Path,
    pub(super) environment: &'a BTreeMap<String, String>,
    pub(super) secrets: &'a [String],
    pub(super) queries: &'a MaintenanceQueries,
    pub(super) proof_env: &'a ProofEnvironment,
    pub(super) expected: &'a BTreeMap<String, String>,
    pub(super) migrations: &'a [String],
    pub(super) upgrade: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ReplayBatchStats {
    pub(super) pending_migrations: usize,
    pub(super) duration_ms: u64,
}

pub(super) async fn replay_migrations(
    params: ReplayParams<'_>,
) -> Result<ReplayBatchStats, String> {
    let ReplayParams {
        project,
        scratch,
        environment,
        secrets,
        queries,
        proof_env,
        expected,
        migrations,
        upgrade,
    } = params;
    if migrations.len() < 14 {
        return Err("Complete application history is required.".to_owned());
    }
    let mut entries = Vec::with_capacity(migrations.len());
    for name in migrations {
        let sha = expected
            .get(name)
            .ok_or_else(|| format!("Missing expected digest for migration {name}"))?;
        entries.push(crate::maintenance::daily_updates::MigrationEntry {
            path: format!("supabase/migrations/{name}"),
            sha256: sha.clone(),
        });
    }

    let journal_raw = run_sql(
        project,
        scratch,
        environment,
        secrets,
        &queries.journal,
        180_000,
        true,
    )
    .await?;
    let records: Vec<Value> = serde_json::from_str(&journal_raw)
        .map_err(|_| "Invalid migration journal response.".to_owned())?;
    let applied_count = verified_journal_count(&entries, &records, false, proof_env)?;

    let mut pending = Vec::new();
    for (idx, name) in migrations.iter().enumerate() {
        let source = fs::read_to_string(scratch.join("supabase/migrations").join(name))
            .map_err(|e| e.to_string())?;
        let expected_sha = &entries[idx].sha256;
        if sha256_hex(source.as_bytes()) != *expected_sha {
            return Err("Staged migration contents changed.".to_owned());
        }
        if idx >= applied_count {
            pending.push((name.as_str(), source));
        }
    }

    let batch_started = Instant::now();
    for (name, source) in &pending {
        let mut tx_timeout = MIGRATION_TRANSACTION_TIMEOUT_MS;
        if upgrade {
            let db_bytes_str = run_sql(
                project,
                scratch,
                environment,
                secrets,
                &queries.size,
                30_000,
                false,
            )
            .await?;
            #[cfg_attr(not(unix), allow(unused_variables))]
            let db_bytes: u128 = db_bytes_str
                .parse()
                .map_err(|_| "Invalid database size response.".to_owned())?;
            #[cfg(unix)]
            {
                let stats = rustix::fs::statvfs(&scratch.join("runtime-data/postgres"))
                    .map_err(|_| "Failed to stat postgres headroom.".to_owned())?;
                let avail = u128::from(stats.f_bavail).saturating_mul(u128::from(stats.f_frsize));
                if avail < db_bytes + MIGRATION_RESERVE_BYTES {
                    return Err("Insufficient candidate database migration headroom.".to_owned());
                }
            }
            let elapsed_ms = batch_started.elapsed().as_millis() as i64;
            tx_timeout =
                MIGRATION_TRANSACTION_TIMEOUT_MS.min(MIGRATION_BATCH_TIMEOUT_MS - elapsed_ms);
            if tx_timeout <= 0 {
                return Err("Candidate migration batch deadline exceeded.".to_owned());
            }
        }
        let wrapped = migration_with_history(name, source, tx_timeout, proof_env)?;
        run_sql(
            project,
            scratch,
            environment,
            secrets,
            &wrapped,
            (tx_timeout + 30_000) as u64,
            false,
        )
        .await?;
    }

    let duration_ms = batch_started.elapsed().as_millis() as u64;
    let verify_raw = run_sql(
        project,
        scratch,
        environment,
        secrets,
        &queries.journal,
        180_000,
        true,
    )
    .await?;
    let verify_records: Vec<Value> = serde_json::from_str(&verify_raw)
        .map_err(|_| "Invalid migration journal response.".to_owned())?;
    verified_journal_count(&entries, &verify_records, true, proof_env)?;

    Ok(ReplayBatchStats {
        pending_migrations: pending.len(),
        duration_ms,
    })
}

pub(super) async fn verify_candidate_containers(
    project: &str,
    scratch: &Path,
    compose_file: &Path,
    network: &str,
    configuration: &Value,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
) -> Result<(), String> {
    let auth_id = compose_ps_id(
        project,
        scratch,
        compose_file,
        environment,
        secrets,
        "auth",
        false,
    )
    .await?;
    let auth_container =
        inspect_owned_container(project, &auth_id, scratch, environment, secrets).await?;
    let auth_container_id = auth_container["Id"]
        .as_str()
        .ok_or_else(|| "Missing owned auth container id.".to_owned())?;
    let services = configuration["services"]
        .as_object()
        .ok_or_else(|| "Missing services map.".to_owned())?;
    let mut names: Vec<&String> = services.keys().collect();
    names.sort();
    for name in names {
        let cid = compose_ps_id(
            project,
            scratch,
            compose_file,
            environment,
            secrets,
            name,
            false,
        )
        .await?;
        let val = inspect_owned_container(project, &cid, scratch, environment, secrets).await?;
        if val["State"]["Status"].as_str() != Some("running") {
            return Err(format!("Candidate service {name} is not running."));
        }
        if name != "web" && val["State"]["Health"]["Status"].as_str() != Some("healthy") {
            return Err(format!("Candidate service {name} is not healthy."));
        }
        if services[name]["network_mode"].as_str() == Some("service:auth") {
            if name != "mail-relay" {
                return Err("Unexpected service:auth network mode.".to_owned());
            }
            let expected_mode = format!("container:{auth_container_id}");
            if val["HostConfig"]["NetworkMode"].as_str() != Some(expected_mode.as_str()) {
                return Err(
                    "mail-relay does not share the owned auth network namespace.".to_owned(),
                );
            }
            if val["NetworkSettings"]["Networks"]
                .as_object()
                .is_some_and(|m| !m.is_empty())
            {
                return Err("mail-relay must not expose separate networks.".to_owned());
            }
        } else {
            let nets = val["NetworkSettings"]["Networks"]
                .as_object()
                .ok_or_else(|| format!("Candidate service {name} missing networks."))?;
            if nets.len() != 1 || !nets.contains_key(network) {
                return Err(format!("Candidate service {name} network mismatch."));
            }
        }
        if let Some(bindings) = val["HostConfig"]["PortBindings"].as_object() {
            for arr in bindings.values() {
                if let Some(items) = arr.as_array() {
                    for binding in items {
                        if binding["HostIp"].as_str() != Some("127.0.0.1") {
                            return Err(format!(
                                "Candidate service {name} published outside loopback."
                            ));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
