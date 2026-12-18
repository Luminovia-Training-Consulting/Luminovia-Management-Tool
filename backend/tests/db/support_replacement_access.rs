//! Ported from `scripts/support-replacement-access-db-tests.mjs`.
//! Exercise real document/message/file projection ACLs in owned UUID databases.
//! Default runs preserve current main policy and a stricter predecessor fixture.
//! PORTAL_REVIEW_PR17_COMMIT additionally replays that exact local Git object's
//! real migrations in chronological order; it never fetches or edits a branch.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::process::Command;
use tokio::task::JoinSet;

use crate::qa::QaError;
use crate::qa::academy::format_utc_millis;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, replay_fixture_history, with_test_database,
};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{migration_names, random_uuid, read_migration_text, repo_root};

const SUPPORT_FILE: &str = "20261116121556_internal_support_desk.sql";

fn is_valid_git_migration_path(path: &str) -> bool {
    let Some(file) = path.strip_prefix("supabase/migrations/") else {
        return false;
    };
    let Some(stem) = file.strip_suffix(".sql") else {
        return false;
    };
    let Some((ver, label)) = stem.split_once('_') else {
        return false;
    };
    ver.len() == 14
        && ver.bytes().all(|b| b.is_ascii_digit())
        && !label.is_empty()
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

async fn git_text(args: &[&str]) -> Result<String, QaError> {
    let output = Command::new("git")
        .args(args)
        .current_dir(repo_root())
        .output()
        .await?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(QaError::new(format!(
            "git {} failed: {}",
            args.join(" "),
            stderr.trim()
        )));
    }
    String::from_utf8(output.stdout)
        .map_err(|err| QaError::new(format!("git output not UTF-8: {err}")))
}

async fn migration_sources(
    commit: Option<&str>,
    base_version: &str,
    replay_files: &[&'static str],
) -> Result<BTreeMap<String, String>, QaError> {
    let mut sources = BTreeMap::new();
    for &file in replay_files {
        if &file[..14] > base_version {
            sources.insert(file.to_owned(), read_migration_text(file)?.to_owned());
        }
    }
    if let Some(commit) = commit {
        let tree_out = git_text(&[
            "ls-tree",
            "-r",
            "--name-only",
            commit,
            "supabase/migrations",
        ])
        .await?;
        let paths: Vec<String> = tree_out
            .trim()
            .lines()
            .filter(|line| is_valid_git_migration_path(line))
            .map(str::to_owned)
            .collect();

        let mut set = JoinSet::new();
        for path in paths {
            let spec = format!("{commit}:{path}");
            set.spawn(async move {
                let body = git_text(&["show", &spec]).await?;
                Ok::<(String, String), QaError>((path, body))
            });
        }
        let mut reads = Vec::new();
        while let Some(res) = set.join_next().await {
            reads.push(res.map_err(|e| QaError::new(format!("git task panicked: {e}")))??);
        }

        for (path, body) in reads {
            let file = path
                .rsplit('/')
                .next()
                .ok_or_else(|| QaError::new(format!("Invalid migration path: {path}")))?;
            if &file[..14] <= base_version {
                assert_eq!(
                    body,
                    read_migration_text(file)?,
                    "Accepted common migration differs: {file}"
                );
                continue;
            }
            if let Some(existing) = sources.get(file) {
                assert_eq!(*existing, body, "Shared migration differs: {file}");
            } else {
                sources.insert(file.to_owned(), body);
            }
        }
        assert!(
            sources
                .keys()
                .any(|file| file.contains("assignment_waitlist_and_substitution")),
            "The combined source must contain the real directed substitution module."
        );
    }
    Ok(sources)
}

fn strip_contract_read_branch(previous: &str) -> String {
    const TARGET: &str = "(d.kind='contract' and private.has_permission('contracts.read'))";
    let mut search_from = 0_usize;
    while let Some(rel) = previous[search_from..].find("or") {
        let or_start = search_from + rel;
        let after_or = or_start + 2;
        let ws_end = previous[after_or..]
            .find(|c: char| !c.is_whitespace())
            .map(|off| after_or + off)
            .unwrap_or(previous.len());
        if previous[ws_end..].starts_with(TARGET) {
            let mut ws_start = or_start;
            while ws_start > 0 {
                let Some(ch) = previous[..ws_start].chars().next_back() else {
                    break;
                };
                if ch.is_whitespace() {
                    ws_start -= ch.len_utf8();
                } else {
                    break;
                }
            }
            let match_end = ws_end + TARGET.len();
            let mut out = String::with_capacity(previous.len() - (match_end - ws_start));
            out.push_str(&previous[..ws_start]);
            out.push_str(&previous[match_end..]);
            return out;
        }
        search_from = after_or;
    }
    previous.to_owned()
}

struct FileSeed {
    document: String,
    version: String,
}

struct CourseFixture {
    job: String,
    terms: i64,
    run: String,
    claim: String,
    lecturer_room: String,
    participant_room: String,
}

async fn call_expr(
    db: &TestDatabase,
    who: &str,
    expression: &str,
    aal: &str,
) -> Result<String, QaError> {
    db.actor_with_aal(who, aal, &format!("select {expression}"))
        .await
}

async fn call_json(
    db: &TestDatabase,
    who: &str,
    expression: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let raw = call_expr(db, who, expression, aal).await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn seed_file(
    db: &TestDatabase,
    owner: &str,
    scope: &str,
    kind: &str,
    room: Option<&str>,
) -> Result<FileSeed, QaError> {
    let document = random_uuid();
    let version = random_uuid();
    let path = format!("{owner}/{document}/{version}");
    let room_sql = room.map(q).unwrap_or_else(|| "null".to_owned());
    db.sql(&format!(
        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,room_id,original_name,mime_type,size_bytes,status,client_id)\n\
         values({doc},{own},{own},{sc},{kd},{rm},'Fictional private material.txt','text/plain',17,'clean',{c1});\n\
         insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\n\
         values({ver},{doc},{own},{c2},1,{p},'Fictional private material.txt','text/plain',17,'clean',repeat('a',64));\n\
         update public.documents set current_version_id={ver} where id={doc}",
        doc = q(&document),
        own = q(owner),
        sc = q(scope),
        kd = q(kind),
        rm = room_sql,
        c1 = q(&random_uuid()),
        ver = q(&version),
        c2 = q(&random_uuid()),
        p = q(&path),
    ))
    .await?;
    Ok(FileSeed { document, version })
}

async fn assert_file_access(
    db: &TestDatabase,
    who: &str,
    item: &FileSeed,
    allowed: bool,
    aal: &str,
) -> Result<(), QaError> {
    assert_eq!(
        call_expr(
            db,
            who,
            &format!(
                "count(*)from public.documents where id={}",
                q(&item.document)
            ),
            aal,
        )
        .await?,
        if allowed { "1" } else { "0" }
    );
    assert_eq!(
        call_expr(
            db,
            who,
            &format!(
                "count(*)from public.document_versions where id={}and document_id={}and status='clean'",
                q(&item.version),
                q(&item.document),
            ),
            aal,
        )
        .await?,
        if allowed { "1" } else { "0" }
    );
    assert_eq!(
        call_expr(
            db,
            who,
            &format!("private.can_access_document({})", q(&item.document)),
            aal,
        )
        .await?,
        if allowed { "t" } else { "f" }
    );
    Ok(())
}

async fn assert_room_access(
    db: &TestDatabase,
    who: &str,
    room: &str,
    material: &FileSeed,
    allowed: bool,
) -> Result<(), QaError> {
    assert_eq!(
        call_expr(
            db,
            who,
            &format!("count(*)from public.chat_rooms where id={}", q(room)),
            "aal1",
        )
        .await?,
        if allowed { "1" } else { "0" }
    );
    assert_eq!(
        call_expr(
            db,
            who,
            &format!("count(*)from public.messages where room_id={}", q(room)),
            "aal1",
        )
        .await?,
        if allowed { "1" } else { "0" }
    );
    if allowed {
        assert_eq!(
            call_expr(
                db,
                who,
                &format!("count(*)from public.chat_messages({})", q(room)),
                "aal1",
            )
            .await?,
            "1"
        );
    } else {
        let err = call_expr(
            db,
            who,
            &format!("count(*)from public.chat_messages({})", q(room)),
            "aal1",
        )
        .await
        .expect_err("expected Room access denied");
        assert!(
            err.matches("Room access denied"),
            "expected Room access denied, got: {err}"
        );
    }
    assert_file_access(db, who, material, allowed, "aal1").await
}

#[tokio::test]
async fn db_support_replacement_access() {
    if !require_portal_test_mode("db_support_replacement_access") {
        return;
    }

    let replay_files = migration_names().expect("migration archive must decode");
    let readiness_file = replay_files
        .iter()
        .copied()
        .find(|name| name.ends_with("_course_readiness.sql"))
        .expect("The real readiness migration must be present.");
    let base_version = replay_files
        .iter()
        .copied()
        .rfind(|name| *name < readiness_file)
        .map(|name| &name[..14])
        .expect("A complete accepted predecessor must be present.");

    let combined_commit = match std::env::var("PORTAL_REVIEW_PR17_COMMIT") {
        Ok(commit) => {
            assert!(
                commit.len() == 40
                    && commit
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                "Combined review requires one exact local 40-character commit."
            );
            Some(commit)
        }
        Err(_) => None,
    };

    let mut modes: Vec<(&str, Option<&str>)> = vec![("main", None), ("strict", None)];
    if let Some(ref commit) = combined_commit {
        modes.push(("pr17", Some(commit.as_str())));
    }

    let epoch_2048_01_01 = {
        let dt = time::OffsetDateTime::parse(
            "2048-01-01T00:00:00Z",
            &time::format_description::well_known::Rfc3339,
        )
        .expect("2048-01-01 UTC");
        (dt.unix_timestamp_nanos() / 1_000_000) as i64
    };

    for (mode, commit) in modes {
        let sources = migration_sources(commit, base_version, &replay_files)
            .await
            .expect("migration_sources");

        with_test_database(
            "support_replacement_access",
            TestDatabaseOptions::migrations_through(base_version),
            |db| async move {
                let original_oid = Arc::new(Mutex::new(None::<String>));
                let original_body = Arc::new(Mutex::new(None::<String>));

                {
                    let db_setup = db.clone();
                    let oid_slot = original_oid.clone();
                    let body_slot = original_body.clone();
                    let mode_owned = mode.to_owned();
                    replay_fixture_history(
                        db.container(),
                        db.database(),
                        Some(&sources),
                        Some(SUPPORT_FILE),
                        Some(Box::new(move || {
                            Box::pin(async move {
                                if mode_owned == "strict" {
                                    let previous = db_setup
                                        .sql("select pg_get_functiondef('private.can_access_document(uuid)'::regprocedure)")
                                        .await?;
                                    let stronger = strip_contract_read_branch(&previous);
                                    assert_ne!(
                                        stronger, previous,
                                        "Stricter predecessor fixture must apply."
                                    );
                                    db_setup.sql(&stronger).await?;
                                }
                                let oid = db_setup
                                    .sql("select 'private.can_access_document(uuid)'::regprocedure::oid")
                                    .await?;
                                let body = db_setup
                                    .sql("select prosrc from pg_proc where oid='private.can_access_document(uuid)'::regprocedure")
                                    .await?;
                                *oid_slot.lock().expect("oid mutex") = Some(oid);
                                *body_slot.lock().expect("body mutex") = Some(body);
                                Ok(())
                            })
                        })),
                    )
                    .await?;
                }

                let original_oid = original_oid
                    .lock()
                    .expect("oid mutex")
                    .clone()
                    .expect("original_oid set during setup");
                let original_body = original_body
                    .lock()
                    .expect("body mutex")
                    .clone()
                    .expect("original_body set during setup");

                db.apply_password_only_permission_policy().await?;
                let mut checks = 0_usize;

                let manager = random_uuid();
                let source = random_uuid();
                let target = random_uuid();
                let outsider = random_uuid();
                let support = random_uuid();
                let organisation = random_uuid();

                let users_values = [&manager, &source, &target, &outsider, &support]
                    .into_iter()
                    .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
                    .collect::<Vec<_>>()
                    .join(",");
                db.sql(&format!(
                    "insert into auth.users(id,email)values{users_values};\n\
                     insert into public.user_roles(user_id,role)values({mgr},'admin'),({src},'lecturer'),({tgt},'lecturer'),({out},'lecturer'),({sup},'senior_lecturer');\n\
                     insert into public.role_permissions(role,permission)values('senior_lecturer','support.manage');\n\
                     insert into public.organisations(id,name)values({org},'Fictional support replacement academy');\n\
                     update public.profiles set display_name='Fictional private access fixture',time_zone='UTC';",
                    mgr = q(&manager),
                    src = q(&source),
                    tgt = q(&target),
                    out = q(&outsider),
                    sup = q(&support),
                    org = q(&organisation),
                ))
                .await?;

                call_expr(
                    &db,
                    &manager,
                    &format!(
                        "public.set_company_premium({},true,0,{})",
                        q(&organisation),
                        q(&random_uuid())
                    ),
                    "aal1",
                )
                .await?;

                for lecturer in [&source, &target] {
                    seed_file(&db, lecturer, "personal", "cv", None).await?;
                }
                db.sql(&format!(
                    "insert into public.contracts(user_id,status,effective_from,expires_at,version)\n\
                     values({src},'active','2000-01-01T00:00:00Z','2100-01-01T00:00:00Z',1),\n\
                           ({tgt},'active','2000-01-01T00:00:00Z','2100-01-01T00:00:00Z',1);",
                    src = q(&source),
                    tgt = q(&target),
                ))
                .await?;

                // Check 1: predecessor body/OID and all private-clone execution boundaries survive composition
                {
                    assert_eq!(
                        db.sql("select 'private.can_access_document(uuid)'::regprocedure::oid")
                            .await?,
                        original_oid
                    );
                    assert_eq!(
                        db.sql("select prosrc from pg_proc where oid='private.can_access_document_before_support(uuid)'::regprocedure")
                            .await?,
                        original_body
                    );
                    for role in ["anon", "authenticated", "service_role"] {
                        assert_eq!(
                            db.sql(&format!(
                                "select has_function_privilege({},'private.can_access_document_before_support(uuid)','EXECUTE')",
                                q(role)
                            ))
                            .await?,
                            "f"
                        );
                    }
                    let err = call_expr(
                        &db,
                        &source,
                        &format!("private.can_access_document_before_support({})", q(&random_uuid())),
                        "aal1",
                    )
                    .await
                    .expect_err("expected permission denied");
                    assert!(err.matches("permission denied"), "{err}");
                    checks += 1;
                    println!("PASS {mode}: predecessor body/OID and all private-clone execution boundaries survive composition");
                }

                // Check 2: certificate privacy follows the actual predecessor rather than a copied broader policy
                {
                    let certificate = seed_file(&db, &source, "personal", "certificate", None).await?;
                    assert_file_access(&db, &source, &certificate, true, "aal1").await?;
                    assert_file_access(&db, &outsider, &certificate, false, "aal1").await?;
                    assert_file_access(&db, &manager, &certificate, false, "aal1").await?;
                    let contract = seed_file(&db, &source, "personal", "contract", None).await?;
                    assert_file_access(&db, &source, &contract, true, "aal1").await?;
                    assert_file_access(&db, &outsider, &contract, false, "aal1").await?;
                    assert_file_access(&db, &manager, &contract, false, "aal1").await?;
                    checks += 1;
                    println!("PASS {mode}: certificate privacy follows the actual predecessor rather than a copied broader policy");
                }

                // Check 3: support interception denies internal evidence after staff/permission loss even to its uploader
                {
                    let ticket_payload = json!({
                        "title": "Fictional access question",
                        "category": "technical",
                        "description": "Fictional private access regression",
                    })
                    .to_string();
                    let ticket = call_expr(
                        &db,
                        &source,
                        &format!(
                            "public.create_support_ticket({},{})",
                            q(&ticket_payload),
                            q(&random_uuid())
                        ),
                        "aal1",
                    )
                    .await?;
                    let ordinary = seed_file(&db, &source, "personal", "material", None).await?;
                    let internal = seed_file(&db, &support, "personal", "material", None).await?;
                    let ordinary_attach = json!({
                        "document_id": ordinary.document,
                        "internal": false,
                    })
                    .to_string();
                    let internal_attach = json!({
                        "document_id": internal.document,
                        "internal": true,
                    })
                    .to_string();
                    call_expr(
                        &db,
                        &source,
                        &format!(
                            "public.update_support_ticket({},'attach',{},1,{})",
                            q(&ticket),
                            q(&ordinary_attach),
                            q(&random_uuid())
                        ),
                        "aal1",
                    )
                    .await?;
                    call_expr(
                        &db,
                        &support,
                        &format!(
                            "public.update_support_ticket({},'attach',{},2,{})",
                            q(&ticket),
                            q(&internal_attach),
                            q(&random_uuid())
                        ),
                        "aal1",
                    )
                    .await?;
                    assert_file_access(&db, &source, &ordinary, true, "aal1").await?;
                    assert_file_access(&db, &support, &ordinary, true, "aal1").await?;
                    assert_file_access(&db, &outsider, &ordinary, false, "aal1").await?;
                    assert_file_access(&db, &source, &internal, false, "aal1").await?;
                    assert_file_access(&db, &support, &internal, true, "aal1").await?;
                    assert_file_access(&db, &support, &internal, true, "aal1").await?;
                    db.sql("delete from public.role_permissions where role='senior_lecturer'and permission='support.manage'")
                        .await?;
                    assert_file_access(&db, &support, &internal, false, "aal1").await?;
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*)from public.document_versions where id={}",
                            q(&internal.version)
                        ))
                        .await?,
                        "1"
                    );
                    checks += 1;
                    println!("PASS {mode}: support interception denies internal evidence after staff/permission loss even to its uploader");
                }

                let mut sequence = 0_i64;
                for retention in ["sole", "other_assignment", "enrolled", "completed", "removed"] {
                    sequence += 1;
                    let begins = epoch_2048_01_01 + sequence * 7 * 86_400_000;
                    let sessions = [0_i64, 1_i64]
                        .into_iter()
                        .map(|offset| {
                            Ok::<Value, QaError>(json!({
                                "starts_at": format_utc_millis(begins + offset * 86_400_000)?,
                                "ends_at": format_utc_millis(begins + offset * 86_400_000 + 3_600_000)?,
                            }))
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let payload = json!({
                        "title": "Fictional complete access transfer",
                        "customer_name": "Fictional private academy",
                        "delivery_type": "online",
                        "time_zone": "UTC",
                        "location": "https://example.invalid/class",
                        "status": "published",
                        "amount": 120,
                        "total_amount": 240,
                        "currency": "EUR",
                        "rate_unit": "fixed_total",
                        "terms": "Fictional immutable accepted terms",
                        "requires_contract": false,
                        "sessions": sessions,
                    })
                    .to_string();
                    let job = call_expr(
                        &db,
                        &manager,
                        &format!("public.create_job({})", q(&payload)),
                        "aal1",
                    )
                    .await?;
                    let terms: i64 = db
                        .sql(&format!(
                            "select terms_version from public.jobs where id={}",
                            q(&job)
                        ))
                        .await?
                        .parse()
                        .map_err(|e| QaError::new(format!("parse terms_version: {e}")))?;
                    let claimed = call_json(
                        &db,
                        &source,
                        &format!(
                            "public.claim_job({},{},{terms})",
                            q(&job),
                            q(&random_uuid())
                        ),
                        "aal1",
                    )
                    .await?;
                    assert_eq!(claimed["status"], "confirmed");
                    let run = db
                        .sql(&format!(
                            "select course_run_id from public.jobs where id={}",
                            q(&job)
                        ))
                        .await?;
                    db.sql(&format!(
                        "update public.course_runs set organisation_id={} where id={}",
                        q(&organisation),
                        q(&run)
                    ))
                    .await?;
                    let lecturer_room = db
                        .sql(&format!(
                            "select id from public.chat_rooms where job_id={}and kind='lecturer_course'",
                            q(&job)
                        ))
                        .await?;
                    let participant_room = call_expr(
                        &db,
                        &manager,
                        &format!(
                            "public.create_chat_group('Fictional participant room',array[]::uuid[],'participant_course',{})",
                            q(&job)
                        ),
                        "aal1",
                    )
                    .await?;
                    assert_eq!(
                        db.sql(&format!(
                            "select job_id is null from public.chat_rooms where id={}",
                            q(&participant_room)
                        ))
                        .await?,
                        "t"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select exists(select 1 from public.chat_members m\n\
                                join private.participant_chat_origins o using(room_id,user_id)\n\
                                where m.room_id={} and m.user_id={}\n\
                                and m.removed_at is null and o.assignment and not o.manual and not o.unknown)",
                            q(&participant_room),
                            q(&source)
                        ))
                        .await?,
                        "t"
                    );

                    let fixture = CourseFixture {
                        job,
                        terms,
                        run,
                        claim: claimed["claim_id"]
                            .as_str()
                            .ok_or_else(|| QaError::new("claim_id missing"))?
                            .to_owned(),
                        lecturer_room,
                        participant_room,
                    };

                    if retention == "other_assignment" {
                        let other = random_uuid();
                        db.sql(&format!(
                            "insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,location,status,amount,currency,rate_unit,total_amount,terms,requires_contract)\n\
                             select {oth},course_run_id,title,customer_name,delivery_type,location,'published',amount,currency,rate_unit,total_amount,terms,requires_contract from public.jobs where id={job};\n\
                             insert into public.job_sessions(job_id,starts_at,ends_at)select {oth},starts_at+interval '2 days',ends_at+interval '2 days'from public.job_sessions where job_id={job}",
                            oth = q(&other),
                            job = q(&fixture.job),
                        ))
                        .await?;
                        let other_claimed = call_json(
                            &db,
                            &source,
                            &format!("public.claim_job({},{},1)", q(&other), q(&random_uuid())),
                            "aal1",
                        )
                        .await?;
                        assert_eq!(other_claimed["status"], "confirmed");
                    }
                    if matches!(retention, "enrolled" | "completed" | "removed") {
                        db.sql(&format!(
                            "insert into public.user_roles(user_id,role)values({src},'participant')on conflict do nothing;\n\
                             insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)values({run},{src},{ret},{mgr})",
                            src = q(&source),
                            run = q(&fixture.run),
                            ret = q(retention),
                            mgr = q(&manager),
                        ))
                        .await?;
                    }
                    if retention == "sole" {
                        db.sql(&format!(
                            "update public.chat_rooms set owner_id={}where id={}",
                            q(&source),
                            q(&fixture.participant_room)
                        ))
                        .await?;
                    }

                    let mut materials = Vec::with_capacity(2);
                    for room in [&fixture.lecturer_room, &fixture.participant_room] {
                        let material =
                            seed_file(&db, &source, "room", "chat", Some(room)).await?;
                        call_expr(
                            &db,
                            &source,
                            &format!(
                                "public.send_message({},'Fictional private course material',{},{})",
                                q(room),
                                q(&random_uuid()),
                                q(&material.document),
                            ),
                            "aal1",
                        )
                        .await?;
                        assert_room_access(&db, &source, room, &material, true).await?;
                        assert_room_access(&db, &target, room, &material, false).await?;
                        materials.push(material);
                    }

                    let before = db
                        .sql(&format!(
                            "select to_jsonb(c)-'status'from public.job_claims c where id={}",
                            q(&fixture.claim)
                        ))
                        .await?;
                    let offer = call_expr(
                        &db,
                        &source,
                        &format!(
                            "public.request_replacement({},'Fictional complete transfer','selected',array[{}]::uuid[],false,{})",
                            q(&fixture.claim),
                            q(&target),
                            q(&random_uuid()),
                        ),
                        "aal1",
                    )
                    .await?;
                    let request = random_uuid();
                    let receipt = call_json(
                        &db,
                        &target,
                        &format!(
                            "public.claim_replacement({},1,{},{})",
                            q(&offer),
                            fixture.terms,
                            q(&request)
                        ),
                        "aal1",
                    )
                    .await?;
                    assert_eq!(receipt["status"], "confirmed");
                    let repeated_receipt = call_json(
                        &db,
                        &target,
                        &format!(
                            "public.claim_replacement({},1,{},{})",
                            q(&offer),
                            fixture.terms,
                            q(&request)
                        ),
                        "aal1",
                    )
                    .await?;
                    assert_eq!(repeated_receipt, receipt);

                    assert_room_access(&db, &source, &fixture.lecturer_room, &materials[0], false)
                        .await?;
                    assert_room_access(&db, &target, &fixture.lecturer_room, &materials[0], true)
                        .await?;
                    assert_room_access(
                        &db,
                        &source,
                        &fixture.participant_room,
                        &materials[1],
                        retention == "other_assignment",
                    )
                    .await?;
                    if retention == "enrolled" || retention == "completed" {
                        assert_eq!(
                            db.sql(&format!(
                                "select exists(select 1 from public.course_enrolments e\n\
                                    join public.chat_members m on m.user_id=e.user_id\n\
                                    where e.course_run_id={} and e.user_id={}\n\
                                    and e.status={} and m.room_id={}\n\
                                    and m.removed_at is null)",
                                q(&fixture.run),
                                q(&source),
                                q(retention),
                                q(&fixture.participant_room),
                            ))
                            .await?,
                            "t"
                        );
                    }
                    assert_room_access(&db, &target, &fixture.participant_room, &materials[1], true)
                        .await?;
                    for (index, room) in [&fixture.lecturer_room, &fixture.participant_room]
                        .into_iter()
                        .enumerate()
                    {
                        assert_room_access(&db, &outsider, room, &materials[index], false).await?;
                    }
                    assert_eq!(
                        db.sql(&format!(
                            "select owner_id from public.chat_rooms where id={}",
                            q(&fixture.participant_room)
                        ))
                        .await?,
                        if retention == "sole" {
                            target.as_str()
                        } else {
                            manager.as_str()
                        }
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select to_jsonb(c)-'status'from public.job_claims c where id={}",
                            q(&fixture.claim)
                        ))
                        .await?,
                        before
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*)from public.assignment_sessions where claim_id={}and released_at is null",
                            q(&fixture.claim)
                        ))
                        .await?,
                        "0"
                    );
                    let new_claim_id = receipt["claim_id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("receipt claim_id missing"))?;
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*)from public.assignment_sessions where claim_id={}and released_at is null",
                            q(new_claim_id)
                        ))
                        .await?,
                        "2"
                    );
                    checks += 1;
                    println!(
                        "PASS {mode}: participant messages/files transfer; independent basis={retention}"
                    );
                }

                println!(
                    "PASS {mode}: {checks} actual SQL access groups; exact predecessor OID retained{}",
                    commit
                        .map(|c| format!("; PR17={c}"))
                        .unwrap_or_default()
                );
                Ok(())
            },
        )
        .await
        .expect("db_support_replacement_access failed");
    }
}
