//! Native compatibility check of the full selfhost stack in an owned Compose project.
//! Preserve test data across the image switch and exercise Auth/API/Storage with Rust tools only.

mod catalogue {
    //! Restore canonical public curriculum rows in the owned disposable candidate database.

    use super::process::run_sql;
    use luminovia_backend::hex::sha256_hex;
    use sea_query::{Alias, Expr, ExprTrait, OnConflict, PostgresQueryBuilder, Query, SimpleExpr};
    use serde::Deserialize;
    use std::{
        collections::{BTreeMap, BTreeSet},
        fs,
        path::Path,
    };

    #[derive(Deserialize)]
    struct CatalogueIdentities {
        blocks: Vec<IdentityBlock>,
        source_ids: BTreeMap<String, String>,
    }

    #[derive(Deserialize)]
    struct IdentityBlock {
        code: String,
        id: String,
        template_id: String,
    }

    #[derive(Deserialize)]
    struct CourseCatalogue {
        schema_version: u64,
        provider: String,
        source_count: usize,
        blocks: Vec<CatalogueBlock>,
    }

    #[derive(Deserialize)]
    struct CatalogueBlock {
        id: String,
        provider: String,
        code: String,
        title: String,
        description: String,
        syllabus: String,
        prerequisites: String,
        duration_days: i64,
        duration_hours: i64,
        theory_percent: Option<i64>,
        practice_percent: Option<i64>,
        notes: String,
        default_template_id: String,
        sources: Vec<CatalogueSource>,
    }

    #[derive(Deserialize)]
    struct CatalogueSource {
        id: String,
        file_name: String,
        sha256: String,
        page_count: i64,
        content_pages: Vec<i64>,
        created_on: String,
        revision_on: String,
        is_primary: bool,
    }

    fn stable_catalogue_id(identities: &CatalogueIdentities, key: &str) -> String {
        if let Some(code) = key.strip_prefix("block:")
            && let Some(b) = identities.blocks.iter().find(|b| b.code == code)
        {
            return b.id.clone();
        }
        if let Some(code) = key.strip_prefix("template:")
            && let Some(b) = identities.blocks.iter().find(|b| b.code == code)
        {
            return b.template_id.clone();
        }
        if key.starts_with("source:")
            && let Some(id) = identities.source_ids.get(&sha256_hex(key.as_bytes()))
        {
            return id.clone();
        }
        let hex = sha256_hex(format!("luminovia-course-catalogue:{key}").as_bytes());
        format!(
            "{}-{}-4{}-a{}-{}",
            &hex[0..8],
            &hex[8..12],
            &hex[13..16],
            &hex[17..20],
            &hex[20..32]
        )
    }

    fn check_text(val: &str) -> Result<(), String> {
        if val.contains('\0') {
            return Err("Invalid catalogue text value.".to_owned());
        }
        Ok(())
    }

    fn uuid_expr(value: &str) -> SimpleExpr {
        Expr::val(value).cast_as(Alias::new("uuid"))
    }

    fn int_array_expr(pages: &[i64]) -> SimpleExpr {
        let vals: Vec<i32> = pages
            .iter()
            .filter_map(|&p| i32::try_from(p).ok())
            .collect();
        Expr::val(vals)
    }

    pub(crate) fn render_catalogue_restore_sql(data_dir: &Path) -> Result<String, String> {
        let cat_raw = fs::read_to_string(data_dir.join("course-building-blocks.json"))
            .map_err(|e| format!("Failed to read course-building-blocks.json: {e}"))?;
        let id_raw = fs::read_to_string(data_dir.join("course-catalogue-identities.json"))
            .map_err(|e| format!("Failed to read course-catalogue-identities.json: {e}"))?;
        let catalogue: CourseCatalogue = serde_json::from_str(&cat_raw)
            .map_err(|e| format!("Invalid course catalogue JSON: {e}"))?;
        let identities: CatalogueIdentities = serde_json::from_str(&id_raw)
            .map_err(|e| format!("Invalid catalogue identities JSON: {e}"))?;

        if catalogue.schema_version != 1
            || catalogue.provider != "course-catalogue"
            || catalogue.blocks.is_empty()
        {
            return Err("Invalid course catalogue.".to_owned());
        }

        let mut seen_ids = BTreeSet::new();
        let mut check_id = |value: &str, key: &str| -> Result<(), String> {
            check_text(value)?;
            if !seen_ids.insert(value.to_owned()) || value != stable_catalogue_id(&identities, key)
            {
                return Err("Unrecognised or repeated catalogue identity.".to_owned());
            }
            Ok(())
        };

        let mut block_ins = Query::insert();
        block_ins
            .into_table(("public", "building_blocks"))
            .columns([
                "id",
                "provider",
                "code",
                "title",
                "description",
                "syllabus",
                "prerequisites",
                "duration_days",
                "duration_hours",
                "theory_percent",
                "practice_percent",
                "notes",
            ])
            .on_conflict(OnConflict::column("id").do_nothing().to_owned());

        let mut source_ins = Query::insert();
        source_ins
            .into_table(("public", "building_block_sources"))
            .columns([
                "id",
                "building_block_id",
                "file_name",
                "sha256",
                "page_count",
                "content_pages",
                "created_on",
                "revision_on",
                "is_primary",
            ])
            .on_conflict(OnConflict::column("id").do_nothing().to_owned());

        let mut tpl_ins = Query::insert();
        tpl_ins
            .into_table(("public", "course_templates"))
            .columns([
                "id",
                "title",
                "description",
                "syllabus",
                "prerequisites",
                "building_block_id",
                "building_block_source_id",
            ])
            .on_conflict(OnConflict::column("id").do_nothing().to_owned());

        let mut link_updates = Vec::with_capacity(catalogue.blocks.len());
        let mut total_sources = 0usize;

        for b in &catalogue.blocks {
            check_id(&b.id, &format!("block:{}", b.code))?;
            check_id(&b.default_template_id, &format!("template:{}", b.code))?;
            if b.provider != catalogue.provider {
                return Err("Each block requires the catalogue namespace.".to_owned());
            }
            for s in [
                &b.provider,
                &b.code,
                &b.title,
                &b.description,
                &b.syllabus,
                &b.prerequisites,
                &b.notes,
            ] {
                check_text(s)?;
            }
            let primaries: Vec<&CatalogueSource> =
                b.sources.iter().filter(|s| s.is_primary).collect();
            if primaries.len() != 1 {
                return Err("Each block requires exactly one primary source.".to_owned());
            }
            block_ins
                .values([
                    uuid_expr(&b.id),
                    Expr::val(&b.provider),
                    Expr::val(&b.code),
                    Expr::val(&b.title),
                    Expr::val(&b.description),
                    Expr::val(&b.syllabus),
                    Expr::val(&b.prerequisites),
                    Expr::val(b.duration_days),
                    Expr::val(b.duration_hours),
                    Expr::val(b.theory_percent),
                    Expr::val(b.practice_percent),
                    Expr::val(&b.notes),
                ])
                .map_err(|e| format!("Failed to build building_blocks insert: {e}"))?;

            for s in &b.sources {
                check_id(&s.id, &format!("source:{}:{}", s.file_name, s.sha256))?;
                if s.content_pages.is_empty()
                    || s.content_pages
                        .iter()
                        .any(|&p| p <= 0 || p > s.page_count || i32::try_from(p).is_err())
                {
                    return Err("Invalid catalogue source pages.".to_owned());
                }
                for txt in [&s.file_name, &s.sha256, &s.created_on, &s.revision_on] {
                    check_text(txt)?;
                }
                source_ins
                    .values([
                        uuid_expr(&s.id),
                        uuid_expr(&b.id),
                        Expr::val(&s.file_name),
                        Expr::val(&s.sha256),
                        Expr::val(s.page_count),
                        int_array_expr(&s.content_pages),
                        Expr::val(&s.created_on).cast_as(Alias::new("date")),
                        Expr::val(&s.revision_on).cast_as(Alias::new("date")),
                        Expr::val(s.is_primary),
                    ])
                    .map_err(|e| format!("Failed to build building_block_sources insert: {e}"))?;
                total_sources += 1;
            }

            let tpl_title = format!("{} · {}", b.code, b.title);
            tpl_ins
                .values([
                    uuid_expr(&b.default_template_id),
                    Expr::val(&tpl_title),
                    Expr::val(&b.description),
                    Expr::val(&b.syllabus),
                    Expr::val(&b.prerequisites),
                    uuid_expr(&b.id),
                    uuid_expr(&primaries[0].id),
                ])
                .map_err(|e| format!("Failed to build course_templates insert: {e}"))?;

            let mut upd = Query::update();
            upd.table(("public", "building_blocks"))
                .value("default_template_id", uuid_expr(&b.default_template_id))
                .and_where(Expr::col("id").eq(uuid_expr(&b.id)))
                .and_where(Expr::col("default_template_id").is_null());
            link_updates.push(upd.to_string(PostgresQueryBuilder));
        }

        if catalogue.source_count != total_sources {
            return Err("Catalogue source count mismatch.".to_owned());
        }

        let mut stmts = vec![
            "begin;".to_owned(),
            "set local search_path=pg_catalog;".to_owned(),
            format!("{};", block_ins.to_string(PostgresQueryBuilder)),
            format!("{};", source_ins.to_string(PostgresQueryBuilder)),
            format!("{};", tpl_ins.to_string(PostgresQueryBuilder)),
        ];
        for upd in link_updates {
            stmts.push(format!("{upd};"));
        }
        stmts.push("commit;".to_owned());
        Ok(stmts.join("\n"))
    }

    pub(super) async fn restore_catalogue_if_present(
        scratch: &Path,
        candidate_root: &Path,
        project: &str,
        environment: &BTreeMap<String, String>,
        secrets: &[String],
    ) -> Result<(), String> {
        let data_dir = if scratch
            .join("backend/data/course-building-blocks.json")
            .is_file()
        {
            scratch.join("backend/data")
        } else if candidate_root
            .join("backend/data/course-building-blocks.json")
            .is_file()
        {
            candidate_root.join("backend/data")
        } else if scratch.join("data/course-building-blocks.json").is_file() {
            scratch.join("data")
        } else if candidate_root
            .join("data/course-building-blocks.json")
            .is_file()
        {
            candidate_root.join("data")
        } else {
            return Ok(());
        };
        let sql = render_catalogue_restore_sql(&data_dir)?;
        run_sql(project, scratch, environment, secrets, &sql, 30_000, false).await?;
        Ok(())
    }
}
mod compose;
mod config;
mod diagnostics;
mod migrations {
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
    pub(crate) fn baseline_fixture_migrations(
        migrations: &[String],
    ) -> Result<Vec<String>, String> {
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
                    let stats = rustix::fs::statvfs(scratch.join("runtime-data/postgres"))
                        .map_err(|_| "Failed to stat postgres headroom.".to_owned())?;
                    let avail =
                        u128::from(stats.f_bavail).saturating_mul(u128::from(stats.f_frsize));
                    if avail < db_bytes + MIGRATION_RESERVE_BYTES {
                        return Err(
                            "Insufficient candidate database migration headroom.".to_owned()
                        );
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
}
mod phases;
mod process;
mod suites;
#[cfg(test)]
mod tests;

use super::{
    is_sha40_lower,
    runner::{ProofEnvironment, require_replay_mode},
};
use process::{CleanupTarget, cleanup_owned_resources};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
};

pub(crate) const OWNERSHIP_LABEL: &str = "org.luminovia.candidate";
pub(super) const MIGRATION_TRANSACTION_TIMEOUT_MS: i64 = 240_000;
pub(super) const MIGRATION_BATCH_TIMEOUT_MS: i64 = 900_000;
#[cfg(unix)]
pub(super) const MIGRATION_RESERVE_BYTES: u128 = 2 * 1024 * 1024 * 1024;
pub(super) const LEGACY_CLAMAV_AMD64_IMAGE: &str =
    "clamav/clamav@sha256:cc5dfc094ba3afcec914ce00a860e9263d24ac6625131fc69c943cdd2bae5f56";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CandidateScope {
    pub(crate) project: String,
    pub(crate) network: String,
    pub(crate) directory: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CandidatePorts {
    pub(crate) public: u16,
    pub(crate) api: u16,
    pub(crate) mail: u16,
}

#[derive(Debug, Clone)]
pub(crate) struct CandidateCheckOptions {
    pub(crate) baseline_root: Option<PathBuf>,
    pub(crate) candidate_root: Option<PathBuf>,
    pub(crate) baseline_commit: Option<String>,
    pub(crate) proof_output: Option<PathBuf>,
}

fn host_total_memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let meminfo = fs::read_to_string("/proc/meminfo").ok()?;
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
                return kb.checked_mul(1024);
            }
        }
        None
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn service_images_map(configuration: &Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(svcs) = configuration["services"].as_object() {
        for (name, svc) in svcs {
            if let Some(img) = svc["image"].as_str() {
                out.insert(name.clone(), img.to_owned());
            }
        }
    }
    out
}

fn link_candidate_www(scratch: &Path) -> Result<(), String> {
    let releases_candidate = scratch.join("www/releases/candidate");
    fs::create_dir_all(&releases_candidate).map_err(|e| e.to_string())?;
    fs::write(
        releases_candidate.join("index.html"),
        "<!doctype html><title>Fictional candidate fixture</title>",
    )
    .map_err(|e| e.to_string())?;
    let current = scratch.join("www/current");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("releases/candidate", &current).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(&current).map_err(|e| e.to_string())?;
        fs::copy(
            releases_candidate.join("index.html"),
            current.join("index.html"),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn validate_checkouts_and_proof(
    options: &CandidateCheckOptions,
    repo_root: &Path,
) -> Result<(PathBuf, PathBuf, Option<PathBuf>), String> {
    let baseline_root_raw = options
        .baseline_root
        .as_ref()
        .ok_or_else(|| "An explicit archived baseline checkout is required.".to_owned())?;
    if !baseline_root_raw.is_absolute() {
        return Err("An explicit archived baseline checkout is required.".to_owned());
    }
    let baseline_root = fs::canonicalize(baseline_root_raw)
        .map_err(|_| "Invalid baseline checkout directory.".to_owned())?;
    let candidate_root = fs::canonicalize(options.candidate_root.as_deref().unwrap_or(repo_root))
        .map_err(|_| "Invalid candidate checkout directory.".to_owned())?;

    let proof_output = if let Some(out) = &options.proof_output {
        let commit = options.baseline_commit.as_deref().unwrap_or("");
        if !is_sha40_lower(commit) || !out.is_absolute() {
            return Err("Invalid baselineCommit or non-absolute proofOutput.".to_owned());
        }
        let mut cursor = out.parent();
        while let Some(p) = cursor {
            if p.exists()
                && fs::symlink_metadata(p)
                    .map_err(|e| e.to_string())?
                    .file_type()
                    .is_symlink()
            {
                return Err("Proof output cannot traverse symlinked directories.".to_owned());
            }
            cursor = p.parent().filter(|parent| *parent != p);
        }
        let mut ancestor = out.parent();
        let mut resolved_out = out.clone();
        let mut suffix_parts = Vec::new();
        if let Some(name) = out.file_name() {
            suffix_parts.push(name.to_os_string());
        }
        while let Some(p) = ancestor {
            if let Ok(canon) = fs::canonicalize(p) {
                resolved_out = canon;
                for part in suffix_parts.iter().rev() {
                    resolved_out.push(part);
                }
                break;
            }
            if let Some(name) = p.file_name() {
                suffix_parts.push(name.to_os_string());
            }
            ancestor = p.parent().filter(|parent| *parent != p);
        }
        let repo_canon = fs::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
        for checkout in [repo_canon.as_path(), &candidate_root, &baseline_root] {
            let outside = match config::relative_from(checkout, &resolved_out) {
                Some(r) => {
                    let s = r.to_string_lossy();
                    s == ".." || s.starts_with("../") || s.starts_with("..\\")
                }
                None => true,
            };
            if !outside {
                return Err("Proof output must stay outside source checkouts.".to_owned());
            }
        }
        if fs::symlink_metadata(out).is_ok() {
            return Err("Refusing to overwrite an existing proof.".to_owned());
        }
        Some(out.clone())
    } else {
        None
    };

    for source in [&baseline_root, &candidate_root] {
        let meta = fs::symlink_metadata(source).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            return Err("Checkout root cannot be a symlink.".to_owned());
        }
        for rel in [
            "deploy/hostinger/compose.yml",
            "deploy/hostinger/selfhost/compose.yml",
        ] {
            let fmeta = fs::symlink_metadata(source.join(rel)).map_err(|e| e.to_string())?;
            if !fmeta.is_file() || fmeta.file_type().is_symlink() {
                return Err(format!("Missing required file {rel} in checkout."));
            }
        }
    }
    for rel in ["backend/Cargo.toml", "backend/Cargo.lock"] {
        let fmeta = fs::symlink_metadata(candidate_root.join(rel)).map_err(|e| e.to_string())?;
        if !fmeta.is_file() || fmeta.file_type().is_symlink() {
            return Err(format!(
                "Missing required file {rel} in candidate checkout."
            ));
        }
    }
    Ok((baseline_root, candidate_root, proof_output))
}

fn validated_local_docker_host() -> Result<String, String> {
    let docker_host =
        env::var("DOCKER_HOST").unwrap_or_else(|_| "unix:///var/run/docker.sock".to_owned());
    if !docker_host.starts_with("unix://") && !docker_host.starts_with("npipe://") {
        let parsed = reqwest::Url::parse(&docker_host)
            .map_err(|_| "Docker context is not a supported local endpoint.".to_owned())?;
        if !matches!(parsed.scheme(), "tcp" | "http" | "https")
            || !matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
        {
            return Err("Refusing non-local DOCKER_HOST for candidate check.".to_owned());
        }
    }
    Ok(docker_host)
}

/// Start owned Compose resources, verify data before/after upgrading, and clean up owned resources.
pub(crate) async fn check_candidate(options: CandidateCheckOptions) -> Result<(), String> {
    require_replay_mode()?;
    let proof_env = ProofEnvironment::from_process();
    let repo_root = super::runner::repo_root();
    let (baseline_root, candidate_root, proof_output) =
        validate_checkouts_and_proof(&options, &repo_root)?;

    if let Some(mem) = host_total_memory_bytes()
        && mem < 6 * 1024 * 1024 * 1024
    {
        return Err(
            "Candidate checks require a separate runner with at least 6 GiB of RAM.".to_owned(),
        );
    }
    let docker_host = validated_local_docker_host()?;

    let mut rand_id = [0u8; 12];
    getrandom::fill(&mut rand_id).map_err(|e| e.to_string())?;
    let hex_id: String = rand_id.iter().map(|b| format!("{b:02x}")).collect();
    let project = format!("luminovia-portal-test-{hex_id}");
    let mut builder = tempfile::Builder::new();
    builder.prefix("luminovia-candidate-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let scratch_dir = builder
        .tempdir()
        .map_err(|e| format!("Failed to create candidate scratch: {e}"))?;
    let scratch = scratch_dir.path().to_path_buf();
    let scope = CandidateScope {
        project: project.clone(),
        network: format!("{project}-backend"),
        directory: scratch.clone(),
    };
    let environment = config::clean_candidate_environment(&docker_host);
    let compose_file = scratch.join("candidate-compose.json");
    let mut secrets: Vec<String> = Vec::new();
    let mut network_created = false;
    let mut has_configuration = false;
    let mut web_image_for_cleanup = String::new();

    let run_result = phases::execute_candidate_phases(phases::CandidateRunContext {
        baseline_root: &baseline_root,
        candidate_root: &candidate_root,
        baseline_commit: &options.baseline_commit,
        proof_output: proof_output.as_ref(),
        proof_env: &proof_env,
        scope: &scope,
        scratch: &scratch,
        compose_file: &compose_file,
        environment: &environment,
        secrets: &mut secrets,
        network_created: &mut network_created,
        has_configuration: &mut has_configuration,
        web_image_for_cleanup: &mut web_image_for_cleanup,
    })
    .await;

    if run_result.is_err() {
        diagnostics::collect_failure_diagnostics(
            &project,
            &scratch,
            &compose_file,
            &environment,
            &secrets,
        )
        .await;
    }

    let cleanup_result = cleanup_owned_resources(CleanupTarget {
        project: &project,
        network: &scope.network,
        scratch: &scratch,
        environment: &environment,
        secrets: &secrets,
        network_created,
        has_configuration,
        web_image_for_cleanup: &web_image_for_cleanup,
    })
    .await;

    if env::var("GITHUB_ACTIONS").ok().as_deref() == Some("true") {
        if let Err(ref err) = run_result {
            println!(
                "{}",
                diagnostics::format_github_actions_error_annotation(err, &secrets)
            );
        } else if let Err(ref err) = cleanup_result {
            println!(
                "{}",
                diagnostics::format_github_actions_error_annotation(err, &secrets)
            );
        }
    }

    let (mut summary, pg_proof) = run_result?;
    cleanup_result?;
    summary["cleanupPassed"] = json!(true);

    if let (Some(out_path), Some(proof)) = (proof_output, pg_proof) {
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            config::set_dir_private(parent)?;
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out_path)
            .map_err(|e| format!("Failed to write proof output: {e}"))?;
        let text = serde_json::to_string_pretty(&proof).map_err(|e| e.to_string())? + "\n";
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    println!("{summary}");
    Ok(())
}

pub(super) async fn cli(args: &[OsString]) -> Result<(), String> {
    if args.is_empty() || (args.len() == 1 && args[0] == "--help") {
        println!(
            "Read-only by default. --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT tests a real retained-data old-to-candidate eight-service upgrade with fictional data and removes only owned resources. Requires Docker, OpenSSL and Cargo; never run on KVM1."
        );
        return Ok(());
    }
    if args.first().and_then(|s| s.to_str()) == Some("--run") {
        let rest = &args[1..];
        if rest.len() < 2 || !rest.len().is_multiple_of(2) {
            return Err(
                "Use --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT, or --help.".to_owned(),
            );
        }
        let mut baseline_root = None;
        let mut baseline_commit = None;
        let mut proof_output = None;
        let mut seen = BTreeSet::new();
        for pair in rest.as_chunks::<2>().0 {
            let k = pair[0].to_str().ok_or_else(|| "Invalid flag".to_owned())?;
            let v = pair[1].to_str().ok_or_else(|| "Invalid value".to_owned())?;
            if !seen.insert(k) {
                return Err(format!("Duplicate flag {k}"));
            }
            match k {
                "--baseline-root" => baseline_root = Some(PathBuf::from(v)),
                "--baseline-commit" => baseline_commit = Some(v.to_owned()),
                "--proof-output" => proof_output = Some(PathBuf::from(v)),
                _ => {
                    return Err(
                        "Use --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT, or --help."
                            .to_owned(),
                    );
                }
            }
        }
        return check_candidate(CandidateCheckOptions {
            baseline_root,
            candidate_root: None,
            baseline_commit,
            proof_output,
        })
        .await;
    }
    Err("Use --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT, or --help.".to_owned())
}
