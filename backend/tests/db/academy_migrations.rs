//! Ported from `scripts/academy-migrations-db-tests.mjs`.
//! Verifies native Academy migration readiness, rollback, source prefix
//! protection, independent target checks, concurrent retry, and ef8a724f
//! upgrade retention across both dedicated editions.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::is_uuid_lower;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::sync::OnceCell;
use tokio::time::timeout;

use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits,
    AcademyMigrationSource, AcademyTerms, MigrationLedgerReceipt, PrepareAcademyOptions,
    QuotaUsageReceipt, academy_migration_inventory, configure_academy_course_access,
    format_utc_millis, load_academy_migrations, now_ms, prepare_academy_installation,
    read_academy_installation_status, sign_academy_licence,
};
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_migration_replay_lock, with_test_database,
};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{collect_utf8, random_uuid, repo_root, sha256_hex};

static PLANNER_BIN: OnceCell<PathBuf> = OnceCell::const_new();

fn require_replay_mode() -> Result<(), QaError> {
    let mode = std::env::var("PORTAL_RUST_STORAGE_ONLY").unwrap_or_else(|_| "0".to_owned());
    match mode.as_str() {
        "0" => Ok(()),
        "1" => Err(QaError::new(
            "Storage-only mode forbids SQL replay. Use a separate isolated rehearsal.",
        )),
        _ => Err(QaError::new("Invalid PORTAL_RUST_STORAGE_ONLY value.")),
    }
}

async fn run_cargo_planner_build(
    cargo_bin: &str,
    prefix_args: &[&str],
    checkout: &Path,
    manifest: &Path,
    target_dir: &Path,
) -> Result<bool, QaError> {
    let mut cmd = Command::new(cargo_bin);
    cmd.args(prefix_args);
    cmd.args([
        "build",
        "--locked",
        "--offline",
        "--quiet",
        "--bin",
        "migration-history",
        "--manifest-path",
    ]);
    cmd.arg(manifest);
    cmd.arg("--target-dir");
    cmd.arg(target_dir);
    cmd.current_dir(checkout);
    cmd.env_clear();
    for key in ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "TMPDIR"] {
        if let Ok(val) = std::env::var(key) {
            cmd.env(key, val);
        }
    }
    cmd.env("CARGO_PROFILE_DEV_DEBUG", "0");
    cmd.env("CARGO_INCREMENTAL", "0");
    cmd.env("CARGO_BUILD_JOBS", "1");
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());
    cmd.kill_on_drop(true);
    let status = timeout(Duration::from_secs(300), cmd.status())
        .await
        .map_err(|_| QaError::new("academy_migration_planner_required"))??;
    Ok(status.success())
}

async fn migration_planner() -> Result<&'static PathBuf, QaError> {
    require_replay_mode()?;
    PLANNER_BIN
        .get_or_try_init(|| async {
            if std::env::var("LUMINOVIA_INSTALLED_READER").ok().as_deref() == Some("1") {
                let binary = PathBuf::from("/opt/luminovia-recovery/bin/migration-history");
                let meta = fs::symlink_metadata(&binary)
                    .map_err(|_| QaError::new("unsafe_installed_recovery_planner"))?;
                if !meta.is_file() {
                    return Err(QaError::new("unsafe_installed_recovery_planner"));
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    let mode = meta.mode();
                    if meta.uid() != 0 || (mode & 0o022) != 0 || (mode & 0o100) == 0 {
                        return Err(QaError::new("unsafe_installed_recovery_planner"));
                    }
                }
                return Ok(binary);
            }

            let checkout = repo_root();
            let crate_dir = checkout.join("scripts/revamp/migration-history");
            let manifest = crate_dir.join("Cargo.toml");
            let target_dir = crate_dir.join("target");

            let built =
                run_cargo_planner_build("cargo", &["+1.100.1"], &checkout, &manifest, &target_dir)
                    .await
                    .unwrap_or(false);
            if !built {
                let cargo_env = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
                let fallback_ok =
                    run_cargo_planner_build(&cargo_env, &[], &checkout, &manifest, &target_dir)
                        .await
                        .unwrap_or(false);
                if !fallback_ok {
                    return Err(QaError::new("academy_migration_planner_required"));
                }
            }
            let bin_name = format!("migration-history{}", std::env::consts::EXE_SUFFIX);
            Ok(target_dir.join("debug").join(bin_name))
        })
        .await
}

fn validate_fixture_container(container: &str) -> bool {
    let expected = std::env::var("PORTAL_DB_CONTAINER")
        .unwrap_or_else(|_| "supabase_db_luminovia-portal".to_owned());
    if container != expected {
        return false;
    }
    match container.strip_prefix("supabase_db_luminovia-portal") {
        Some("") => true,
        Some(rest) => match rest.strip_prefix("-test") {
            Some("") => true,
            Some(suffix) => match suffix.strip_prefix('-') {
                Some(tag) => {
                    !tag.is_empty()
                        && tag
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                }
                None => false,
            },
            None => false,
        },
        None => false,
    }
}

fn validate_academy_fixture_database(database: &str) -> bool {
    ["academy_migration_", "academy_upgrade_retention_"]
        .iter()
        .any(|prefix| {
            database
                .strip_prefix(prefix)
                .is_some_and(|hex| is_lower_hex(hex, 32))
        })
}

/// Runs the Academy fixture planner against a `TestDatabase`-owned target,
/// mirroring `runAcademyFixture` in `scripts/testing/academy-replay.mjs`.
async fn run_academy_fixture(
    installation_id: &str,
    edition: &str,
    migrations: &[AcademyMigrationSource],
    container: &str,
    database: &str,
) -> Result<String, QaError> {
    if !validate_fixture_container(container)
        || !validate_academy_fixture_database(database)
        || !is_uuid_lower(installation_id)
        || !matches!(edition, "customer-self-hosted" | "customer-managed")
        || migrations.is_empty()
        || migrations.len() > 4096
    {
        return Err(QaError::new("academy_migration_target"));
    }

    let root = tempfile::Builder::new()
        .prefix("academy-fixture-")
        .tempdir()?;
    let directory = root.path().join("supabase").join("migrations");
    fs::create_dir_all(&directory)?;

    let mut previous = String::new();
    let mut bytes = 0_usize;
    for migration in migrations {
        let ver = &migration.version;
        let name = &migration.name;
        let source = &migration.source;
        if ver.len() != 14
            || !ver.bytes().all(|b| b.is_ascii_digit())
            || ver <= &previous
            || name.is_empty()
            || name.len() > 236
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            || source.trim().is_empty()
            || source.contains('\0')
        {
            return Err(QaError::new("academy_migration_source"));
        }
        bytes += source.len();
        if bytes > 32 * 1024 * 1024 {
            return Err(QaError::new("academy_migration_source"));
        }
        let file_path = directory.join(format!("{ver}_{name}.sql"));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file_path)?;
        file.write_all(source.as_bytes())?;
        previous = ver.clone();
    }

    require_replay_mode()?;
    let planner = migration_planner().await?;
    let mut cmd = Command::new(planner);
    cmd.arg("academy-fixture")
        .arg(root.path())
        .arg(installation_id)
        .arg(edition)
        .arg(container)
        .arg(database);
    cmd.env_clear();
    if let Ok(path_env) = std::env::var("PATH") {
        cmd.env("PATH", path_env);
    }
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|_| QaError::new("academy_fixture_spawn"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| QaError::new("academy_fixture_spawn"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| QaError::new("academy_fixture_spawn"))?;

    let (out_res, err_res, status_res) = timeout(Duration::from_secs(600), async {
        tokio::join!(collect_utf8(stdout), collect_utf8(stderr), child.wait())
    })
    .await
    .map_err(|_| QaError::new("academy_fixture_failed"))?;

    let status = status_res?;
    let out = out_res?;
    let err = err_res?;
    if status.success() {
        Ok(out.trim().to_owned())
    } else {
        let msg = err.trim();
        Err(QaError::new(if msg.is_empty() {
            "academy_fixture_failed".to_owned()
        } else {
            msg.to_owned()
        }))
    }
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching '{pattern}'"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

#[derive(Clone)]
struct LicenceFixture {
    envelope: String,
    keypair: AcademyKeyPair,
    expected: AcademyExpected,
    now: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RetainedState {
    auth: Value,
    chat: Value,
    attachment: Value,
    object: String,
    enrolment: String,
    quiz: Value,
}

#[tokio::test]
async fn db_academy_migration() {
    if !require_portal_test_mode("db_academy_migration") {
        return;
    }

    with_test_database(
        "academy_migration",
        TestDatabaseOptions::migrations_through("00000000000000"),
        |db: Arc<TestDatabase>| async move {
            let installation_id = random_uuid();
            let edition = "customer-self-hosted";
            let original = AcademyMigrationSource {
                version: "20700101000001".to_owned(),
                name: "fictional_initial".to_owned(),
                source: "begin; create table public.fictional_academy(id text primary key); commit;\n"
                    .to_owned(),
            };
            let upgrade = AcademyMigrationSource {
                version: "20700101000002".to_owned(),
                name: "fictional_upgrade".to_owned(),
                source: "begin; alter table public.fictional_academy add column active boolean not null default true; select false; commit;\n"
                    .to_owned(),
            };

            let apply = |migrations: Vec<AcademyMigrationSource>| {
                let installation_id = installation_id.clone();
                let container = db.container().to_owned();
                let database = db.database().to_owned();
                async move {
                    run_academy_fixture(&installation_id, edition, &migrations, &container, &database)
                        .await
                }
            };

            assert_rejects(
                apply(vec![original.clone()]).await,
                "Native Auth, Storage and Realtime are not ready",
            );
            db.sql(
                "create schema storage;
    create table storage.objects(id uuid);
    create table storage.buckets(id text);
    create publication supabase_realtime;",
            )
            .await?;
            db.sql(&format!("insert into storage.objects values ({});", q(&random_uuid())))
                .await?;
            assert_rejects(
                apply(vec![original.clone()]).await,
                "populated internal database",
            );
            db.sql("delete from storage.objects;").await?;

            let failed = AcademyMigrationSource {
                source: "begin; create table public.fictional_academy(id text primary key); select 1/0; commit;\n"
                    .to_owned(),
                ..original.clone()
            };
            assert_rejects(apply(vec![failed]).await, "Academy database session failed");
            assert_eq!(
                db.sql("select to_regclass('public.fictional_academy') is null;")
                    .await?,
                "t"
            );
            assert_eq!(
                db.sql("select count(*) from supabase_migrations.schema_migrations")
                    .await?,
                "0"
            );
            let applied_one: Value = serde_json::from_str(&apply(vec![original.clone()]).await?)?;
            assert_eq!(applied_one["migration_count"], 1);

            db.sql(&format!(
                "create schema private;
    create table private.installation_identity(installation_id uuid, edition text, singleton boolean);
    insert into private.installation_identity values ({}, {}, true);
    insert into auth.users(id,email) values ({},'retained@example.invalid');
    insert into public.fictional_academy values ('retained');",
                q(&installation_id),
                q(edition),
                q(&random_uuid()),
            ))
            .await?;

            assert_rejects(
                run_academy_fixture(
                    &random_uuid(),
                    edition,
                    &[original.clone(), upgrade.clone()],
                    db.container(),
                    db.database(),
                )
                .await,
                "dedicated database identity does not match",
            );
            assert_rejects(
                apply(vec![
                    AcademyMigrationSource {
                        source: format!("{}\n", original.source),
                        ..original.clone()
                    },
                    upgrade.clone(),
                ])
                .await,
                "not an exact prefix",
            );
            assert_rejects(apply(vec![upgrade.clone()]).await, "not an exact prefix");

            let (r1, r2) = tokio::join!(
                apply(vec![original.clone(), upgrade.clone()]),
                apply(vec![original.clone(), upgrade.clone()]),
            );
            for receipt_raw in [r1?, r2?] {
                let receipt: Value = serde_json::from_str(&receipt_raw)?;
                assert_eq!(
                    receipt,
                    json!({
                        "migration_count": 2,
                        "last_version": upgrade.version,
                    })
                );
            }

            assert_eq!(
                db.sql("select id || ':' || active from public.fictional_academy")
                    .await?,
                "retained:true"
            );
            assert_eq!(
                db.sql("select count(*) from auth.users where email='retained@example.invalid'")
                    .await?,
                "1"
            );
            assert_rejects(apply(vec![original]).await, "not an exact prefix");
            println!("PASS native migration readiness, rollback, source prefix protection, independent target, concurrent retry and retained data");
            Ok(())
        },
    )
    .await
    .expect("db_academy_migration failed");
}

#[tokio::test]
async fn db_academy_upgrade_retention() {
    if !require_portal_test_mode("db_academy_upgrade_retention") {
        return;
    }

    let installed_release = "ef8a724fb0b8c71897cc7e22470bfad6bd2cf75f";
    let ledger = load_academy_migrations().expect("load academy migrations");
    let legacy = ledger
        .iter()
        .find(|m| m.version == "20261123021230")
        .expect("legacy 20261123021230 migration must exist")
        .clone();
    let baseline: Vec<AcademyMigrationSource> = ledger
        .iter()
        .filter(|m| m.version.as_str() <= "20261122030050")
        .cloned()
        .collect();
    assert_eq!(baseline.len(), 259);
    let baseline_digest_input = format!(
        "{}\n",
        baseline
            .iter()
            .map(|m| sha256_hex(m.source.as_bytes()))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(
        sha256_hex(baseline_digest_input.as_bytes()),
        "5ed2235e57863c472c72b2c2dc425f7ca2d6394af3876e5157f2a765f1861b0f",
        "The Academy upgrade fixture must start with the exact ef8a724f migration inventory",
    );

    for edition in ["customer-self-hosted", "customer-managed"] {
        let edition_owned = edition.to_owned();
        let ledger_clone = ledger.clone();
        let legacy_clone = legacy.clone();
        let baseline_clone = baseline.clone();

        with_test_database(
            "academy_upgrade_retention",
            TestDatabaseOptions::migrations_through("00000000000000"),
            move |db: Arc<TestDatabase>| async move {
                let edition = edition_owned.as_str();
                let installation_id = random_uuid();
                let manager = random_uuid();
                let learner = random_uuid();
                let outsider = random_uuid();
                let organisation = random_uuid();
                let template = random_uuid();
                let course = random_uuid();
                let link = random_uuid();
                let document = random_uuid();
                let version = random_uuid();
                let resource = random_uuid();
                let storage_object = random_uuid();
                let message_request = random_uuid();

                db.sql(
                    "
        create schema storage;
        create table storage.buckets (id text primary key, name text, public boolean,
          file_size_limit bigint, allowed_mime_types text[]);
        create table storage.objects (id uuid primary key, bucket_id text references storage.buckets, name text);
        alter table storage.buckets enable row level security;
        alter table storage.objects enable row level security;
        grant usage on schema storage to authenticated;
        grant select on storage.objects to authenticated;
        create policy fictional_storage_access on storage.objects for select to authenticated using (true);
        create publication supabase_realtime;
      ",
                )
                .await?;

                let apply = |migrations: &[AcademyMigrationSource]| {
                    let installation_id = installation_id.clone();
                    let edition = edition.to_owned();
                    let container = db.container().to_owned();
                    let database = db.database().to_owned();
                    let migrations = migrations.to_vec();
                    async move {
                        let container_for_fixture = container.clone();
                        with_migration_replay_lock(&container, None, || async move {
                            let raw = run_academy_fixture(
                                &installation_id,
                                &edition,
                                &migrations,
                                &container_for_fixture,
                                &database,
                            )
                            .await?;
                            let receipt: Value = serde_json::from_str(&raw)?;
                            assert_eq!(
                                receipt,
                                json!({
                                    "migration_count": migrations.len(),
                                    "last_version": migrations.last().unwrap().version,
                                })
                            );
                            Ok(())
                        })
                        .await
                    }
                };

                assert_rejects(
                    run_academy_fixture(
                        &installation_id,
                        edition,
                        &[AcademyMigrationSource {
                            source: format!("{}\n-- changed", legacy_clone.source),
                            ..legacy_clone.clone()
                        }],
                        db.container(),
                        db.database(),
                    )
                    .await,
                    "academy_migration_source",
                );
                apply(&baseline_clone).await?;

                let now = now_ms();
                let date = |days: i64| format_utc_millis(now + days * 86_400_000);
                let keypair = AcademyKeyPair::generate()?;
                let make_licence = |release_commit: &str, issued: i64| -> Result<LicenceFixture, QaError> {
                    let terms = AcademyTerms {
                        installation_id: installation_id.clone(),
                        edition: edition.to_owned(),
                        release_commit: release_commit.to_owned(),
                        issued_at: date(issued)?,
                        starts_at: date(-2)?,
                        expires_at: date(15)?,
                        grace_until: date(16)?,
                        modules: ["lms".to_owned()],
                        limits: AcademyLimits {
                            seat_count: 10,
                            storage_bytes: 500_000,
                            api_requests_per_minute: 60,
                        },
                    };
                    let envelope = sign_academy_licence(&terms, &keypair.signing_key)?;
                    Ok(LicenceFixture {
                        envelope,
                        keypair: keypair.clone(),
                        expected: AcademyExpected::from(&terms),
                        now,
                    })
                };

                let installed = make_licence(installed_release, -5)?;
                let candidate = make_licence(&"ab".repeat(20), -3)?;

                let set_access = |release: &LicenceFixture, enabled: bool| {
                    let db = Arc::clone(&db);
                    let opts = AcademyCourseAccessOptions {
                        envelope: release.envelope.clone(),
                        public_key: release.keypair.verifying_key,
                        expected: release.expected.clone(),
                        now_ms: Some(release.now),
                        enabled,
                        release_pdf_brand: None,
                    };
                    async move { configure_academy_course_access(&db, &opts).await }
                };

                prepare_academy_installation(
                    &db,
                    &PrepareAcademyOptions {
                        envelope: installed.envelope.clone(),
                        public_key: installed.keypair.verifying_key,
                        expected: installed.expected.clone(),
                        now_ms: Some(installed.now),
                        first_administrator: None,
                        release_pdf_brand: None,
                    },
                )
                .await?;
                set_access(&installed, true).await?;

                let rpc = |id: &str, endpoint: &str, input: &str| {
                    let db = Arc::clone(&db);
                    let id = id.to_owned();
                    let endpoint = endpoint.to_owned();
                    let input = input.to_owned();
                    async move {
                        db.actor(
                            &id,
                            &format!(
                                "set local request.path={}; set local request.method='POST';
          select public.require_portal_access(); select public.{endpoint}({input});",
                                q(&format!("/rpc/{endpoint}")),
                            ),
                        )
                        .await
                    }
                };

                let accounts = [&manager, &learner, &outsider];
                let accounts_sql = accounts
                    .iter()
                    .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
                    .collect::<Vec<_>>()
                    .join(",");
                let accounts_in = accounts.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
                let body = "Fictional retained Academy message 🧑‍🏫";
                let object_path = "fictional/retained-handbook.pdf";
                let digest = sha256_hex("Fictional retained handbook".as_bytes());

                db.sql(&format!(
                    "
        insert into auth.users(id,email,email_confirmed_at) values
          {accounts_sql};
        insert into public.user_roles(user_id,role) values
          ({},'admin'),({},'participant'),({},'participant');
        insert into public.organisations(id,name) values ({},'Fictional Academy');
        insert into public.course_templates(id,title) values ({},'Fictional course');
        insert into public.course_runs(id,organisation_id,template_id,published)
          values ({},{},{},true);
        insert into private.company_participant_link_requests(id,organisation_id,requested_by,
          request_id,luminovia_user_id,target_user_id,status,expires_at)
          select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '2 days'
          from public.profiles where id={};
        insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
          values ({},{},'active',{},{},now());
        insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
          values ({},{},{},'personal','material','retained-handbook.pdf','application/pdf',27,'clean',{});
        insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
          values ({},{},{},{},1,{},'retained-handbook.pdf','application/pdf',27,'clean',{},'Luminovia file format validation v1');
        insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
          values ({},{},{},'participants','material',{});
        insert into storage.objects values ({},'portal-clean',{});
      ",
                    q(&manager),
                    q(&learner),
                    q(&outsider),
                    q(&organisation),
                    q(&template),
                    q(&course),
                    q(&organisation),
                    q(&template),
                    q(&link),
                    q(&organisation),
                    q(&manager),
                    q(&random_uuid()),
                    q(&learner),
                    q(&organisation),
                    q(&learner),
                    q(&link),
                    q(&manager),
                    q(&document),
                    q(&manager),
                    q(&manager),
                    q(&random_uuid()),
                    q(&version),
                    q(&document),
                    q(&manager),
                    q(&random_uuid()),
                    q(object_path),
                    q(&digest),
                    q(&resource),
                    q(&course),
                    q(&version),
                    q(&manager),
                    q(&storage_object),
                    q(object_path),
                ))
                .await?;

                rpc(
                    &manager,
                    "manage_course_enrolment",
                    &format!("{},{},'enrolled'", q(&course), q(&learner)),
                )
                .await?;

                db.sql(&format!(
                    "insert into public.course_sessions(course_run_id,starts_at,ends_at)
        values ({},now()-interval '2 hours',now()-interval '1 hour')",
                    q(&course),
                ))
                .await?;

                let activity = |actor_id: &str, action: &str, payload: Value, ver: i64| {
                    let args = format!(
                        "{},{},{},{ver}",
                        q(&course),
                        q(action),
                        q(&payload.to_string()),
                    );
                    let actor_id = actor_id.to_owned();
                    async move {
                        let raw = rpc(&actor_id, "academy_learning_action", &args).await?;
                        Ok::<Value, QaError>(serde_json::from_str(&raw)?)
                    }
                };

                activity(
                    &manager,
                    "quiz_config",
                    json!({
                        "questions": [
                            {
                                "prompt": "Choose the fictional answer",
                                "options": ["A", "B"],
                                "correct": 1,
                            },
                        ],
                        "published": true,
                        "pass_percent": 80,
                        "max_attempts": 2,
                    }),
                    0,
                )
                .await?;

                let quiz_request = random_uuid();
                let saved_quiz = || {
                    activity(
                        &learner,
                        "quiz_attempt",
                        json!({
                            "answers": [1],
                            "request_id": quiz_request,
                        }),
                        1,
                    )
                };
                let quiz_attempt = saved_quiz().await?;
                assert_eq!(quiz_attempt["score"], 100);
                assert_eq!(quiz_attempt["passed"], true);

                let room = rpc(&manager, "academy_ensure_course_chat", &q(&course)).await?;
                let submit = || {
                    rpc(
                        &learner,
                        "send_course_chat_message",
                        &format!("{},{},{}", q(&room), q(body), q(&message_request)),
                    )
                };
                let message = submit().await?;

                let history = |id: &str| {
                    let id = id.to_owned();
                    let room = room.clone();
                    async move {
                        let raw = rpc(&id, "course_chat_messages", &q(&room)).await?;
                        Ok::<Value, QaError>(serde_json::from_str(&raw)?)
                    }
                };
                let file_access = |id: &str| {
                    let id = id.to_owned();
                    let resource = resource.clone();
                    async move {
                        let raw = rpc(
                            &id,
                            "course_document_access",
                            &format!("'resource',{}", q(&resource)),
                        )
                        .await?;
                        Ok::<Value, QaError>(serde_json::from_str(&raw)?)
                    }
                };

                let read_retained = || {
                    let db = Arc::clone(&db);
                    let accounts_in = accounts_in.clone();
                    let storage_object = storage_object.clone();
                    let course = course.clone();
                    let learner = learner.clone();
                    let outsider = outsider.clone();
                    let message = message.clone();
                    let version = version.clone();
                    let digest = digest.clone();
                    async move {
                        let auth = db
                            .sql_json(&format!(
                                "select jsonb_agg(row(id,email,email_confirmed_at) order by id)
          from auth.users where id in ({accounts_in})",
                            ))
                            .await?;
                        let object = db
                            .sql(&format!(
                                "select concat_ws(':',id,bucket_id,name) from storage.objects where id={}",
                                q(&storage_object),
                            ))
                            .await?;
                        let workspace_raw = rpc(&learner, "course_workspace", &q(&course)).await?;
                        let workspace: Value = serde_json::from_str(&workspace_raw)?;
                        let enrolment = db
                            .sql(&format!(
                                "select concat_ws(':',course_run_id,user_id,status)
          from public.course_enrolments where course_run_id={} and user_id={}",
                                q(&course),
                                q(&learner),
                            ))
                            .await?;
                        let chat = history(&learner).await?;
                        let attachment = file_access(&learner).await?;
                        assert_eq!(auth.as_array().unwrap().len(), accounts.len());
                        assert_eq!(
                            object,
                            format!("{storage_object}:portal-clean:{object_path}")
                        );
                        assert_eq!(workspace["id"], course);
                        assert_eq!(workspace["quiz"]["attempts"], 1);
                        assert_eq!(workspace["quiz"]["passed"], true);
                        assert_eq!(workspace["quiz"]["last_score"], 100);
                        assert!(
                            !workspace["quiz"]["questions"][0]
                                .as_object()
                                .unwrap()
                                .contains_key("correct")
                        );
                        assert_eq!(enrolment, format!("{course}:{learner}:enrolled"));
                        assert_eq!(
                            db.actor(
                                &learner,
                                &format!(
                                    "select count(*) from storage.objects where id={}",
                                    q(&storage_object),
                                ),
                            )
                            .await?,
                            "0"
                        );
                        let chat_arr = chat.as_array().unwrap();
                        assert_eq!(chat_arr.len(), 1);
                        assert_eq!(chat_arr[0]["id"], message);
                        assert_eq!(chat_arr[0]["body"], body);
                        assert_eq!(attachment["id"], version);
                        assert_eq!(attachment["sha256"], digest);
                        assert_rejects(
                            rpc(&outsider, "course_workspace", &q(&course)).await,
                            "42501",
                        );
                        assert_rejects(history(&outsider).await, "42501");
                        assert_rejects(file_access(&outsider).await, "42501");
                        Ok::<RetainedState, QaError>(RetainedState {
                            auth,
                            chat,
                            attachment,
                            object,
                            enrolment,
                            quiz: workspace["quiz"].clone(),
                        })
                    }
                };

                let before = read_retained().await?;
                set_access(&installed, false).await?;
                assert_rejects(history(&learner).await, "42501");
                assert_rejects(file_access(&learner).await, "42501");

                apply(&ledger_clone).await?;
                assert_eq!(
                    db.sql(&format!(
                        "select encode(sha256(convert_to(statements[1], 'UTF8')), 'hex')
           from supabase_migrations.schema_migrations where version = {}",
                        q(&legacy_clone.version),
                    ))
                    .await?,
                    sha256_hex(legacy_clone.source.as_bytes()),
                );

                prepare_academy_installation(
                    &db,
                    &PrepareAcademyOptions {
                        envelope: candidate.envelope.clone(),
                        public_key: candidate.keypair.verifying_key,
                        expected: candidate.expected.clone(),
                        now_ms: Some(candidate.now),
                        first_administrator: None,
                        release_pdf_brand: None,
                    },
                )
                .await?;
                set_access(&candidate, true).await?;

                let status = read_academy_installation_status(
                    &db,
                    &crate::qa::academy::AcademyStatusOptions {
                        envelope: candidate.envelope.clone(),
                        public_key: candidate.keypair.verifying_key,
                        expected: candidate.expected.clone(),
                        now_ms: Some(candidate.now),
                        require_exact_licence: false,
                        operational_inventory: true,
                    },
                )
                .await?;
                let inv = academy_migration_inventory(&ledger_clone)?;
                assert_eq!(
                    status.migration_ledger,
                    Some(MigrationLedgerReceipt {
                        count: inv.count,
                        last_version: Some(inv.last_version),
                        sha256: Some(inv.sha256),
                    })
                );
                assert_eq!(
                    status.quota_usage,
                    Some(QuotaUsageReceipt {
                        occupied_seats: 3,
                        used_storage_bytes: 27,
                    })
                );

                let mut quiz_with_state = before.quiz.clone();
                if let Some(obj) = quiz_with_state.as_object_mut() {
                    obj.insert("draft".to_owned(), Value::Null);
                    obj.insert("pool".to_owned(), Value::Null);
                }
                let retained_with_quiz_state = RetainedState {
                    quiz: quiz_with_state,
                    ..before.clone()
                };
                assert_eq!(read_retained().await?, retained_with_quiz_state);
                assert_eq!(submit().await?, message);
                assert_eq!(saved_quiz().await?, quiz_attempt);
                apply(&ledger_clone).await?;
                assert_eq!(read_retained().await?, retained_with_quiz_state);
                println!("PASS {edition} upgrade from ef8a724f: retained accounts, enrolment, quiz progress, course chat and exact clean-file metadata; role and idempotency checks");
                Ok(())
            },
        )
        .await
        .unwrap_or_else(|err| panic!("db_academy_upgrade_retention ({edition}) failed: {err}"));
    }
}
