//! Ported from `scripts/course-document-privacy-db-tests.mjs`.
//! Exercises both optional registry installation orders in owned test databases.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::{collect_utf8, migration_names, random_uuid, read_migration_text, repo_root};

#[derive(Clone)]
struct DocIds {
    id: String,
    version: String,
}

fn is_lower_uuid(value: &str) -> bool {
    let parts: Vec<&str> = value.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12].into_iter().zip(parts).all(|(len, seg)| {
            seg.len() == len && seg.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

async fn build_course_registry_fixture() -> Result<PathBuf, QaError> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let backend_dir = repo_root().join("backend");
    let mut cmd = Command::new(cargo);
    cmd.args([
        "build",
        "--locked",
        "--offline",
        "--message-format=json",
        "--features",
        "finance-db",
        "--example",
        "course_registry_fixture",
    ])
    .current_dir(&backend_dir)
    .env_clear()
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);

    for var in [
        "PATH",
        "HOME",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "RUSTUP_TOOLCHAIN",
        "TMPDIR",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "SYSTEMROOT",
        "SystemRoot",
        "CARGO_TARGET_DIR",
    ] {
        if let Some(val) = std::env::var_os(var) {
            cmd.env(var, val);
        }
    }

    let output = cmd.output().await?;
    if !output.status.success() {
        return Err(QaError::new(format!(
            "academy_native_operator_required: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if row["reason"] == "compiler-artifact"
            && row["target"]["name"] == "course_registry_fixture"
            && let Some(exe) = row["executable"].as_str()
        {
            return Ok(PathBuf::from(exe));
        }
    }
    Err(QaError::new("academy_native_operator_required"))
}

async fn registry_fixture(binary: &Path, input: Value) -> Result<String, QaError> {
    let mut cmd = Command::new(binary);
    cmd.env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(path) = std::env::var_os("PATH") {
        cmd.env("PATH", path);
    }
    #[cfg(windows)]
    for var in ["SYSTEMROOT", "SystemRoot"] {
        if let Some(val) = std::env::var_os(var) {
            cmd.env(var, val);
        }
    }

    let mut child = cmd.spawn()?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| QaError::new("Registry fixture input failed"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| QaError::new("Registry fixture output failed"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| QaError::new("Registry fixture error stream failed"))?;

    let payload = input.to_string();
    let run = async move {
        let write_fut = async move {
            stdin
                .write_all(payload.as_bytes())
                .await
                .map_err(|_| QaError::new("Registry fixture input failed"))?;
            stdin
                .shutdown()
                .await
                .map_err(|_| QaError::new("Registry fixture input failed"))?;
            Ok::<(), QaError>(())
        };
        let mut out_lines = BufReader::new(stdout).lines();
        let out_fut = async move {
            let mut out = String::new();
            while let Some(line) = out_lines.next_line().await? {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&line);
            }
            Ok::<String, QaError>(out)
        };
        let (write_res, out_res, err_res, status_res) =
            tokio::join!(write_fut, out_fut, collect_utf8(stderr), child.wait());
        let status = status_res?;
        let out = out_res?;
        let err = err_res?;
        if !status.success() {
            let code = err.trim();
            if code.len() == 5
                && code
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            {
                return Err(QaError::sql(Some(code.to_owned()), code.to_owned()));
            }
            return Err(QaError::new("Registry fixture failed"));
        }
        write_res?;
        Ok(out.trim().to_owned())
    };

    tokio::time::timeout(Duration::from_secs(30), run)
        .await
        .map_err(|_| QaError::new("Registry fixture failed"))?
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!("select to_jsonb(public.{name}({}))", args.join(",")),
    )
    .await
}

async fn create_document(db: &TestDatabase, owner: &str) -> Result<DocIds, QaError> {
    let id = random_uuid();
    let version = random_uuid();
    db.sql(&format!(
        "insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)
         values ({}, {}, {}, 'personal', 'material', 'Fictional.pdf', 'application/pdf', 10, 'clean', {});
         insert into public.document_versions(id, document_id, uploaded_by, client_id, version, object_path, original_name, mime_type, size_bytes, status, sha256)
         values ({}, {}, {}, {}, 1, {}, 'Fictional.pdf', 'application/pdf', 10, 'clean', {});
         update public.documents
         set current_version_id={}
         where id = {};",
        q(&id),
        q(owner),
        q(owner),
        q(&random_uuid()),
        q(&version),
        q(&id),
        q(owner),
        q(&random_uuid()),
        q(&format!("fictional/{version}")),
        q(&"a".repeat(64)),
        q(&version),
        q(&id),
    ))
    .await?;
    Ok(DocIds { id, version })
}

async fn barrier(db: &TestDatabase, tag: &str, condition: &str) -> Result<(), QaError> {
    for _ in 0..100 {
        if db
            .sql(&format!(
                "select exists(select 1 from pg_stat_activity where datname = current_database() and application_name = {} and {condition})",
                q(tag)
            ))
            .await?
            == "t"
        {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("Controlled {condition} barrier not observed");
}

#[tokio::test]
async fn db_course_document_privacy() {
    if !crate::qa::require_portal_test_mode("db_course_document_privacy") {
        return;
    }

    let migration_files = migration_names().expect("migration names");
    let operational_start = migration_files
        .iter()
        .copied()
        .find(|name| name.ends_with("_course_readiness.sql"));
    let metadata_contract_through = migration_files
        .iter()
        .copied()
        .rfind(|name| operational_start.is_none_or(|start| *name < start))
        .map(|name| &name[..14])
        .expect("The real course predecessor must be present.");

    let binary = Arc::new(
        build_course_registry_fixture()
            .await
            .expect("build course_registry_fixture"),
    );
    let fixture = registry_fixture(&binary, json!({ "action": "schema" }))
        .await
        .expect("schema action");
    assert!(fixture.ends_with(';'));

    let mut count = 0_usize;
    for module_first in [false, true] {
        let through = if module_first {
            "20261116091014"
        } else {
            metadata_contract_through
        };
        let migration_files = migration_files.clone();
        let fixture = fixture.clone();
        let binary = Arc::clone(&binary);
        let group_count = with_test_database(
            "course_privacy",
            TestDatabaseOptions::migrations_through(through),
            move |db| async move {
                let mut local_count = 0_usize;
                let mode = if module_first {
                    "module-first"
                } else {
                    "root-first"
                };

                // In one order the optional module predates course_resources itself. In the
                // other order the root migration must operate safely with no module present.
                if module_first {
                    db.sql(&fixture).await?;
                    for file in migration_files.iter().copied().filter(|file| {
                        &file[..14] > "20261116091014"
                            && &file[..14] <= metadata_contract_through
                    }) {
                        db.sql(read_migration_text(file)?).await?;
                    }
                }
                db.apply_password_only_permission_policy().await?;

                let manager = random_uuid();
                let learner = random_uuid();
                let template = random_uuid();
                let run = random_uuid();
                let enquiry = random_uuid();
                let org = random_uuid();

                db.sql(&format!(
                    "insert into auth.users(id, email)
                     values ({}, 'manager@example.invalid'),
                            ({}, 'learner@example.invalid');
                     insert into public.user_roles
                     values ({}, 'admin'),
                            ({}, 'participant');
                     insert into public.organisations(id, name)
                     values ({}, 'Fictional privacy academy');
                     insert into public.course_templates(id, title)
                     values ({}, 'Fictional privacy course');
                     insert into public.course_runs(id, template_id, organisation_id)
                     values ({}, {}, {});
                     insert into public.course_enrolments(course_run_id, user_id, status, enrolled_by)
                     values ({}, {}, 'enrolled', {});",
                    q(&manager),
                    q(&learner),
                    q(&manager),
                    q(&learner),
                    q(&org),
                    q(&template),
                    q(&run),
                    q(&template),
                    q(&org),
                    q(&run),
                    q(&learner),
                    q(&manager),
                ))
                .await?;

                let workspace = |who: &str| {
                    let db = db.clone();
                    let who = who.to_owned();
                    let run = run.clone();
                    async move { rpc(&db, &who, "course_workspace", &[q(&run)]).await }
                };

                if db
                    .sql("select to_regprocedure('public.set_company_premium(uuid,boolean,integer,uuid)') is not null")
                    .await?
                    == "t"
                {
                    rpc(
                        &db,
                        &manager,
                        "set_company_premium",
                        &[q(&org), "true".to_owned(), "0".to_owned(), q(&random_uuid())],
                    )
                    .await?;
                }

                let share = |version: &str, who: &str| {
                    let db = db.clone();
                    let who = who.to_owned();
                    let run = run.clone();
                    let payload = json!({
                        "version_id": version,
                        "audience": "participants",
                        "category": "material",
                    })
                    .to_string();
                    async move {
                        rpc(
                            &db,
                            &who,
                            "course_workspace_action",
                            &[q(&run), q("resource_share"), q(&payload), "0".to_owned()],
                        )
                        .await
                    }
                };
                let access = |id: &str, who: &str| {
                    let db = db.clone();
                    let who = who.to_owned();
                    let id = id.to_owned();
                    async move {
                        rpc(&db, &who, "course_document_access", &[q("resource"), q(&id)]).await
                    }
                };
                let remove = |id: &str| {
                    let db = db.clone();
                    let manager = manager.clone();
                    let run = run.clone();
                    let payload = json!({ "id": id }).to_string();
                    async move {
                        rpc(
                            &db,
                            &manager,
                            "course_workspace_action",
                            &[q(&run), q("resource_remove"), q(&payload), "0".to_owned()],
                        )
                        .await
                    }
                };

                // Check 1: normal exact V1 personal material remains available without owner document RLS
                {
                    let doc = create_document(&db, &manager).await?;
                    let shared = share(&doc.version, &manager).await?;
                    let resource = shared["id"].as_str().expect("resource id").to_owned();
                    assert_eq!(access(&resource, &learner).await?["id"], doc.version);
                    assert_eq!(
                        db.actor(
                            &learner,
                            &format!(
                                "select count(*)
                                 from public.documents
                                 where id = {}",
                                q(&doc.id)
                            ),
                        )
                        .await?,
                        "0"
                    );
                    assert_eq!(
                        workspace(&learner).await?["resources"][0]["version_id"],
                        doc.version
                    );
                    remove(&resource).await?;
                    local_count += 1;
                    println!(
                        "PASS {mode}: normal exact V1 personal material remains available without owner document RLS"
                    );
                }

                if !module_first {
                    db.sql(&fixture).await?;
                }
                db.sql(&format!(
                    "insert into private.website_enquiries(id)
                     values ({})",
                    q(&enquiry)
                ))
                .await?;

                let attach = |doc: DocIds,
                              who: String,
                              expected: i32,
                              request: String,
                              label: String,
                              tag: String,
                              hold: bool| {
                    let binary = Arc::clone(&binary);
                    let container = db.container().to_owned();
                    let database = db.database().to_owned();
                    let enquiry = enquiry.clone();
                    async move {
                        let id = registry_fixture(
                            &binary,
                            json!({
                                "action": "attach",
                                "container": container,
                                "database": database,
                                "actor": who,
                                "enquiry": enquiry,
                                "version": doc.version,
                                "expected": expected,
                                "request": request,
                                "label": label,
                                "tag": tag,
                                "hold": hold,
                            }),
                        )
                        .await?;
                        assert!(is_lower_uuid(&id), "expected UUID, got {id}");
                        Ok::<String, QaError>(id)
                    }
                };

                // Check 2: enquiry registration requires management permission and a reviewed label
                {
                    let owned = create_document(&db, &learner).await?;
                    let err = attach(
                        owned.clone(),
                        learner.clone(),
                        1,
                        random_uuid(),
                        "Fictional purpose".to_owned(),
                        "registry".to_owned(),
                        false,
                    )
                    .await
                    .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");

                    let err = attach(
                        owned,
                        manager.clone(),
                        1,
                        random_uuid(),
                        "Fictional purpose".to_owned(),
                        "registry".to_owned(),
                        false,
                    )
                    .await
                    .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");

                    let doc = create_document(&db, &manager).await?;
                    for label in ["   ".to_owned(), "a".repeat(201)] {
                        let err = attach(
                            doc.clone(),
                            manager.clone(),
                            1,
                            random_uuid(),
                            label,
                            "registry".to_owned(),
                            false,
                        )
                        .await
                        .expect_err("expected 22023");
                        assert!(err.matches("22023"), "{err}");
                    }
                    assert_eq!(
                        db.sql("select count(*) from private.website_enquiry_attachment_requests")
                            .await?,
                        "0"
                    );
                    local_count += 1;
                    println!(
                        "PASS {mode}: enquiry registration requires management permission and a reviewed label"
                    );
                }

                // Check 3: registries selector, creation, old resource and gateway fail closed
                for registry in [
                    "support_attachments",
                    "website_enquiry_attachments",
                    "accounting_customer_invoices",
                ] {
                    let doc = create_document(&db, &manager).await?;
                    let shared = share(&doc.version, &manager).await?;
                    let resource = shared["id"].as_str().expect("resource id").to_owned();
                    // This privileged metadata insert models pre-fix historical coexistence;
                    // it deliberately does not claim a public domain registration permits it.
                    let insert_sql = if registry == "website_enquiry_attachments" {
                        format!(
                            "insert into private.{registry}(enquiry_id, document_id, version_id, label, attached_by)
                             values ({}, {}, {}, 'Legacy fixture', {})",
                            q(&enquiry),
                            q(&doc.id),
                            q(&doc.version),
                            q(&manager),
                        )
                    } else {
                        format!(
                            "insert into private.{registry}(document_id)
                             values ({})",
                            q(&doc.id),
                        )
                    };
                    db.sql(&insert_sql).await?;

                    assert!(
                        !workspace(&manager).await?["share_options"]
                            .as_array()
                            .expect("share_options")
                            .iter()
                            .any(|v| v["id"] == doc.version)
                    );
                    assert!(
                        !workspace(&learner).await?["resources"]
                            .as_array()
                            .expect("resources")
                            .iter()
                            .any(|r| r["id"] == resource)
                    );
                    let err = share(&doc.version, &manager)
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");

                    let err = access(&resource, &learner)
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");

                    let err = db
                        .sql(&format!(
                            "insert into private.course_resources(run_id, version_id, audience, category, created_by)
                             values ({}, {}, 'all', 'material', {})",
                            q(&run),
                            q(&doc.version),
                            q(&manager),
                        ))
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");

                    // Withdrawing an invalid historical association remains possible, but
                    // restoring it is another guarded resource registration.
                    remove(&resource).await?;
                    let err = db
                        .sql(&format!(
                            "update private.course_resources
                             set removed_at=null
                             where id = {}",
                            q(&resource)
                        ))
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    local_count += 1;
                    println!(
                        "PASS {mode}: {registry}: selector, creation, old resource and gateway fail closed"
                    );
                }

                // Check 4: native enquiry registration refuses active and removed course history
                {
                    for removed in [false, true] {
                        let doc = create_document(&db, &manager).await?;
                        let shared = share(&doc.version, &manager).await?;
                        let resource = shared["id"].as_str().expect("resource id").to_owned();
                        if removed {
                            remove(&resource).await?;
                        }
                        let err = attach(
                            doc.clone(),
                            manager.clone(),
                            1,
                            random_uuid(),
                            "Fictional purpose".to_owned(),
                            "registry".to_owned(),
                            false,
                        )
                        .await
                        .expect_err("expected 42501");
                        assert!(err.matches("42501"), "{err}");
                        assert_eq!(
                            db.sql(&format!(
                                "select count(*)
                                 from private.website_enquiry_attachments
                                 where document_id = {}",
                                q(&doc.id)
                            ))
                            .await?,
                            "0"
                        );
                    }
                    local_count += 1;
                    println!(
                        "PASS {mode}: native enquiry registration refuses active and removed course history"
                    );
                }

                // Check 5: native enquiry registration before course share is private
                {
                    let doc = create_document(&db, &manager).await?;
                    let special_request = random_uuid();
                    let special_label = "Dossier d’École 'Test' ㊀\n\\q".to_owned();
                    let registered = attach(
                        doc.clone(),
                        manager.clone(),
                        1,
                        special_request.clone(),
                        special_label.clone(),
                        "registry".to_owned(),
                        false,
                    )
                    .await?;
                    assert_eq!(
                        attach(
                            doc.clone(),
                            manager.clone(),
                            1,
                            special_request,
                            special_label,
                            "registry".to_owned(),
                            false,
                        )
                        .await?,
                        registered
                    );
                    let err = share(&doc.version, &manager)
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    assert!(
                        !workspace(&manager).await?["share_options"]
                            .as_array()
                            .expect("share_options")
                            .iter()
                            .any(|v| v["id"] == doc.version)
                    );
                    local_count += 1;
                    println!(
                        "PASS {mode}: native enquiry registration before course share is private"
                    );
                }

                // Check 6: exact retries keep a single attachment, request, event and audit receipt
                {
                    let doc = create_document(&db, &manager).await?;
                    let retry_request = random_uuid();
                    let (res_a, res_b) = tokio::join!(
                        attach(
                            doc.clone(),
                            manager.clone(),
                            2,
                            retry_request.clone(),
                            "  Fictional purpose  ".to_owned(),
                            "registry".to_owned(),
                            false,
                        ),
                        attach(
                            doc.clone(),
                            manager.clone(),
                            2,
                            retry_request.clone(),
                            "Fictional purpose".to_owned(),
                            "registry".to_owned(),
                            false,
                        ),
                    );
                    let id = res_a?;
                    let concurrent = res_b?;
                    assert_eq!(concurrent, id);
                    assert_eq!(
                        attach(
                            doc.clone(),
                            manager.clone(),
                            2,
                            retry_request.clone(),
                            "Fictional purpose".to_owned(),
                            "registry".to_owned(),
                            false,
                        )
                        .await?,
                        id
                    );

                    let err = attach(
                        doc.clone(),
                        manager.clone(),
                        2,
                        retry_request.clone(),
                        "Changed".to_owned(),
                        "registry".to_owned(),
                        false,
                    )
                    .await
                    .expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");

                    let err = attach(
                        doc.clone(),
                        manager.clone(),
                        3,
                        retry_request.clone(),
                        "Fictional purpose".to_owned(),
                        "registry".to_owned(),
                        false,
                    )
                    .await
                    .expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");

                    let other = create_document(&db, &manager).await?;
                    let err = attach(
                        other.clone(),
                        manager.clone(),
                        2,
                        retry_request.clone(),
                        "Fictional purpose".to_owned(),
                        "registry".to_owned(),
                        false,
                    )
                    .await
                    .expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");

                    let err = attach(
                        other,
                        manager.clone(),
                        2,
                        random_uuid(),
                        "Fictional purpose".to_owned(),
                        "registry".to_owned(),
                        false,
                    )
                    .await
                    .expect_err("expected 40001");
                    assert!(err.matches("40001"), "{err}");

                    let receipt_raw = registry_fixture(
                        &binary,
                        json!({
                            "action": "receipt",
                            "container": db.container(),
                            "database": db.database(),
                            "actor": manager,
                            "enquiry": enquiry,
                            "document": doc.id,
                            "version": doc.version,
                            "request": retry_request,
                            "attachment": id,
                            "label": "Fictional purpose",
                        }),
                    )
                    .await?;
                    let receipt: Value = serde_json::from_str(&receipt_raw)?;
                    assert_eq!(
                        receipt,
                        json!({
                            "version": 3,
                            "attachments": 1,
                            "requests": 1,
                            "events": 1,
                            "audits": 1,
                        })
                    );
                    local_count += 1;
                    println!(
                        "PASS {mode}: exact retries keep a single attachment, request, event and audit receipt"
                    );
                }

                // Check 7: enquiry registration lock commits before waiting course action is rechecked
                {
                    let tag = format!("private_registration_{}", random_uuid());
                    let other = create_document(&db, &manager).await?;
                    let pending_fut = attach(
                        other.clone(),
                        manager.clone(),
                        3,
                        random_uuid(),
                        "Race purpose".to_owned(),
                        tag.clone(),
                        true,
                    );
                    let pending = tokio::spawn(pending_fut);
                    barrier(
                        &db,
                        &tag,
                        "state='idle in transaction' and query like '%registry_hold%'",
                    )
                    .await?;

                    let waiter = format!("{tag}_wait");
                    let waiting = {
                        let db = db.clone();
                        let manager = manager.clone();
                        let run = run.clone();
                        let version = other.version.clone();
                        let waiter = waiter.clone();
                        let payload = json!({
                            "version_id": version,
                            "audience": "participants",
                            "category": "material",
                        })
                        .to_string();
                        tokio::spawn(async move {
                            db.actor(
                                &manager,
                                &format!(
                                    "select set_config('application_name',{},true);select public.course_workspace_action({},'resource_share',{},0)",
                                    q(&waiter),
                                    q(&run),
                                    q(&payload),
                                ),
                            )
                            .await
                        })
                    };
                    barrier(&db, &waiter, "wait_event_type='Lock'").await?;

                    let pending_res = pending
                        .await
                        .map_err(|e| QaError::new(format!("pending task panicked: {e}")))?;
                    assert!(pending_res.is_ok(), "{pending_res:?}");

                    let waiting_res = waiting
                        .await
                        .map_err(|e| QaError::new(format!("waiting task panicked: {e}")))?;
                    let err = waiting_res.expect_err("expected waiting course action to fail");
                    assert!(err.matches("42501"), "{err}");

                    assert_eq!(
                        db.sql(&format!(
                            "select count(*)
                             from private.course_resources
                             where version_id = {}",
                            q(&other.version)
                        ))
                        .await?,
                        "0"
                    );
                    local_count += 1;
                    println!(
                        "PASS {mode}: enquiry registration lock commits before waiting course action is rechecked"
                    );
                }

                // Check 8: course share lock commits before waiting native enquiry registration sees retained history
                {
                    let doc = create_document(&db, &manager).await?;
                    let tag = format!("course_registration_{}", random_uuid());
                    let pending = {
                        let db = db.clone();
                        let manager = manager.clone();
                        let run = run.clone();
                        let version = doc.version.clone();
                        let tag = tag.clone();
                        let payload = json!({
                            "version_id": version,
                            "audience": "participants",
                            "category": "material",
                        })
                        .to_string();
                        tokio::spawn(async move {
                            db.actor(
                                &manager,
                                &format!(
                                    "select set_config('application_name',{},true);select public.course_workspace_action({},'resource_share',{},0);select pg_sleep(2)",
                                    q(&tag),
                                    q(&run),
                                    q(&payload),
                                ),
                            )
                            .await
                        })
                    };
                    barrier(&db, &tag, "wait_event='PgSleep'").await?;

                    let waiter = format!("{tag}_wait");
                    let waiting_fut = attach(
                        doc.clone(),
                        manager.clone(),
                        4,
                        random_uuid(),
                        "Fictional purpose".to_owned(),
                        waiter.clone(),
                        false,
                    );
                    let waiting = tokio::spawn(waiting_fut);
                    barrier(&db, &waiter, "wait_event_type='Lock'").await?;

                    let pending_res = pending
                        .await
                        .map_err(|e| QaError::new(format!("pending task panicked: {e}")))?;
                    assert!(pending_res.is_ok(), "{pending_res:?}");

                    let waiting_res = waiting
                        .await
                        .map_err(|e| QaError::new(format!("waiting task panicked: {e}")))?;
                    let err = waiting_res.expect_err("expected waiting enquiry attach to fail");
                    assert!(err.matches("42501"), "{err}");

                    assert_eq!(
                        db.sql(&format!(
                            "select count(*)
                             from private.website_enquiry_attachments
                             where document_id = {}",
                            q(&doc.id)
                        ))
                        .await?,
                        "0"
                    );
                    local_count += 1;
                    println!(
                        "PASS {mode}: course share lock commits before waiting native enquiry registration sees retained history"
                    );
                }

                // Check 9: new helpers are private and course wrappers keep current capability/permission
                {
                    let err = db
                        .actor(&manager, "select private.course_document_is_dedicated(null)")
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    assert_eq!(workspace(&manager).await?["access"]["manager"], true);
                    db.sql(&format!(
                        "update public.profiles
                         set active= false
                         where id = {}",
                        q(&manager)
                    ))
                    .await?;
                    let err = workspace(&manager).await.expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    local_count += 1;
                    println!(
                        "PASS {mode}: new helpers are private and course wrappers keep current capability/permission"
                    );
                }

                Ok(local_count)
            },
        )
        .await
        .expect("db_course_document_privacy failed");
        count += group_count;
    }

    println!("Passed {count} course privacy PostgreSQL groups (native registry + course actions).");
}
