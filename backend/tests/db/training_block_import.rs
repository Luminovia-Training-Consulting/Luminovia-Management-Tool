use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{QaError, random_uuid};

const PARALLEL_TITLE: &str = "Fictional simultaneous module";
const REVIEWED_TITLE: &str = "Reviewed fictional module";
const PRIVATE_NOTE: &str = "Private fictional negotiation and outline";
const TRAINING_MODULE: &str = "fictional-topic-for-qualification";
const CUSTOMER_PLAN: i64 = 495_107;
const TARGET_MARGIN: i64 = 192_409;
const LECTURER_BUDGET: i64 = 302_698;
const DOCUMENT_NAME: &str = "Fictional facilitator outline.pdf";
const DOCUMENT_BYTES: i64 = 58;

fn document_hash() -> String {
    "ab".repeat(32)
}

fn document_path() -> String {
    format!("Fictional source archive/{DOCUMENT_NAME}")
}

fn approval_value() -> Value {
    json!({
        "code": "FICTIONAL",
        "description": "Released fictional module outline",
        "terms": "Fictional complete-module agreement",
        "lecturer_fee_cents": 200_000,
        "delivery_type": "online",
    })
}

fn merge_object(mut base: Value, patch: Value) -> Value {
    if let (Some(base_map), Value::Object(patch_map)) = (base.as_object_mut(), patch) {
        for (k, v) in patch_map {
            base_map.insert(k, v);
        }
    }
    base
}

fn json_eq_js(a: &Value, b: &Value) -> bool {
    if a == b {
        return true;
    }
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if let (Some(ia), Some(ib)) = (na.as_i128(), nb.as_i128()) {
                return ia == ib;
            }
            if let (Some(fa), Some(fb)) = (na.as_f64(), nb.as_f64()) {
                return fa == fb;
            }
            false
        }
        (Value::Array(aa), Value::Array(bb)) => {
            aa.len() == bb.len() && aa.iter().zip(bb).all(|(x, y)| json_eq_js(x, y))
        }
        (Value::Object(ma), Value::Object(mb)) => {
            ma.len() == mb.len()
                && ma
                    .iter()
                    .all(|(k, va)| mb.get(k).is_some_and(|vb| json_eq_js(va, vb)))
        }
        _ => false,
    }
}

fn assert_json_eq(actual: &Value, expected: &Value) {
    assert!(
        json_eq_js(actual, expected),
        "JSON mismatch:\n  actual:   {actual}\n  expected: {expected}"
    );
}

fn assert_err_matches(err: QaError, patterns: &[&str]) {
    assert!(
        patterns.iter().any(|p| err.matches(p)),
        "expected error matching {patterns:?}, got: {err}"
    );
}

fn assert_does_not_contain_any(text: &str, forbidden: &[&str]) {
    for pattern in forbidden {
        assert!(
            !text.contains(pattern),
            "unexpected match for '{pattern}' in {text}"
        );
    }
}

fn str_field<'a>(val: &'a Value, key: &str) -> Result<&'a str, QaError> {
    val.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| QaError::new(format!("Expected string field '{key}' in {val}")))
}

fn json_param(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

async fn rpc(db: &Arc<TestDatabase>, who: &str, expression: &str) -> Result<Value, QaError> {
    let raw = db
        .actor(
            who,
            &format!("select coalesce(to_jsonb(public.{expression}),'null'::jsonb)"),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

/// Builds explicit example dates and offsets, independent of the private import file.
fn example_sessions(index: usize) -> Vec<Value> {
    let summer = index >= 16;
    let offset = if summer { "+02:00" } else { "+01:00" };
    let first_monday = if summer { 1 } else { 7 };
    let mut days = vec![0, 1, 2, 3, 4, 7, 8, 9];
    if index.is_multiple_of(2) {
        days.push(10);
    }
    days.into_iter()
        .map(|day| {
            let date = format!(
                "2041-{}-{:02}",
                if summer { "07" } else { "01" },
                first_monday + day
            );
            let start_time = if index == 4 { "13:15" } else { "08:00" };
            let end_time = if index == 4 {
                "14:00"
            } else if day == 4 {
                "11:15"
            } else {
                "13:00"
            };
            json!({
                "starts_at": format!("{date}T{start_time}:00{offset}"),
                "ends_at": format!("{date}T{end_time}:00{offset}"),
            })
        })
        .collect()
}

/// Mirrors the production-sized input shape while containing only invented data.
fn fictional_package() -> Value {
    let doc_hash = document_hash();
    let doc_path = document_path();
    let jobs: Vec<Value> = (0..32_usize)
        .map(|index| {
            let module_key = if !(5..29).contains(&index) {
                TRAINING_MODULE.to_owned()
            } else {
                format!("fictional-module-{index}")
            };
            let title = if index < 2 {
                PARALLEL_TITLE.to_owned()
            } else {
                format!("Fictional module {index}")
            };
            let has_docs = index == 0 || index == 4;
            let documents = if has_docs {
                vec![json!({
                    "name": DOCUMENT_NAME,
                    "path": doc_path,
                    "sha256": doc_hash,
                    "bytes": DOCUMENT_BYTES,
                })]
            } else {
                Vec::new()
            };
            json!({
                "external_id": format!("fictional-block-{index}"),
                "module_key": module_key,
                "title": title,
                "department": "it",
                "provisional": ([3, 12, 19].contains(&index)),
                "document_status": if has_docs { "archive_match_version_unconfirmed" } else { "missing" },
                "documents": documents,
                "sessions": example_sessions(index),
                "description": PRIVATE_NOTE,
                "customer_fee_cents": CUSTOMER_PLAN,
                "target_margin_cents": TARGET_MARGIN,
                "lecturer_budget_cents": LECTURER_BUDGET,
                "standard_fee_cents": 200_000,
            })
        })
        .collect();

    let external_rows: Vec<Value> = jobs
        .iter()
        .map(|job| {
            let sessions = job["sessions"].as_array().expect("sessions array");
            let first_date = &sessions[0]["starts_at"].as_str().expect("starts_at")[..10];
            let last_date = &sessions.last().expect("last session")["starts_at"]
                .as_str()
                .expect("starts_at")[..10];
            json!({
                "external_id": job["external_id"],
                "title": job["title"],
                "role": "external",
                "first_date": first_date,
                "last_date": last_date,
                "sessions": sessions,
            })
        })
        .collect();

    let mut internal_schedule = external_rows.clone();
    for index in 0..48_usize {
        let mut row = external_rows[index % external_rows.len()].clone();
        row["external_id"] = json!(format!("fictional-internal-{index}"));
        row["title"] = json!(format!("Fictional private planning row {index}"));
        row["role"] = json!("internal");
        internal_schedule.push(row);
    }

    json!({
        "schema_version": 2,
        "source_key": "fictional-annual-training",
        "source_version": "v2:fictional",
        "jobs": jobs,
        "internal_schedule": internal_schedule,
    })
}

/// Real PostgreSQL acceptance for fictional imports, review and whole-block assignment.
/// Ported from `scripts/training-block-import-db-tests.mjs`.
#[tokio::test]
async fn db_training_block_import() {
    if !qa::require_portal_test_mode("db_training_block_import") {
        return;
    }

    with_default_test_database("training_block_import", |db| async move {
        let admin = random_uuid();
        let peer_admin = random_uuid();
        let manager = random_uuid();
        let first = random_uuid();
        let competitor = random_uuid();
        let parallel = random_uuid();
        let unqualified = random_uuid();
        let outsider = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();

        let lecturers = [&first, &competitor, &parallel, &unqualified];
        let all_users = [
            &admin,
            &peer_admin,
            &manager,
            &first,
            &competitor,
            &parallel,
            &unqualified,
            &outsider,
        ];
        let user_rows = all_users
            .iter()
            .enumerate()
            .map(|(i, id)| format!("({},'training-fixture-{i}@example.invalid')", q(id)))
            .collect::<Vec<_>>()
            .join(",");
        let lecturer_roles = lecturers
            .iter()
            .map(|id| format!("({},'lecturer')", q(id)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values
               {user_rows};
             insert into public.user_roles(user_id,role) values
               ({adm},'admin'),({peer},'admin'),({mgr},'management'),
               {lecturer_roles}, ({out},'participant');
             insert into public.organisations(id,name) values
               ({comp},'Fictional teaching organisation'),({other},'Unrelated fictional organisation');",
            adm = q(&admin),
            peer = q(&peer_admin),
            mgr = q(&manager),
            out = q(&outsider),
            comp = q(&company),
            other = q(&other_company),
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&first, &competitor, &parallel, &unqualified], true)
            .await?;

        let unrelated = random_uuid();
        let document = random_uuid();
        let matched_version = random_uuid();
        let mismatched_version = random_uuid();
        let doc_hash = document_hash();
        let doc_path = document_path();
        let approval = approval_value();

        db.sql(&format!(
            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
             values ({unrel},'Unrelated fictional offer','Unrelated fictional organisation','online',
               'draft',5,5,'EUR','fixed_total','Unrelated terms');
             insert into public.job_sessions(job_id,starts_at,ends_at)
             values ({unrel},'2041-01-07T08:00:00+01:00','2041-01-07T13:00:00+01:00');
             insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
             values ({doc},{adm},{adm},'personal','material',{doc_name},'application/pdf',{DOCUMENT_BYTES},'clean',{cid1});
             insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
             values
               ({mv},{doc},{adm},{cid2},1,{mv_path},{doc_name},'application/pdf',{DOCUMENT_BYTES},'clean',{dh}),
               ({mmv},{doc},{adm},{cid3},2,{mmv_path},{doc_name},'application/pdf',{DOCUMENT_BYTES},'clean',{bad_h});
             update public.documents set current_version_id={mmv} where id={doc};",
            unrel = q(&unrelated),
            doc = q(&document),
            adm = q(&admin),
            doc_name = q(DOCUMENT_NAME),
            cid1 = q(&random_uuid()),
            cid2 = q(&random_uuid()),
            cid3 = q(&random_uuid()),
            mv = q(&matched_version),
            mv_path = q(&format!("fictional/{matched_version}")),
            mmv = q(&mismatched_version),
            mmv_path = q(&format!("fictional/{mismatched_version}")),
            dh = q(&doc_hash),
            bad_h = q(&"ba".repeat(32)),
        ))
        .await?;

        let preview = |value: &Value, who: &str, organisation: &str| {
            let db = Arc::clone(&db);
            let expr = format!(
                "preview_training_block_import({},{})",
                q(organisation),
                json_param(value),
            );
            let who = who.to_owned();
            async move { rpc(&db, &who, &expr).await }
        };
        let import_blocks = |value: &Value, token: &str, who: &str, organisation: &str| {
            let db = Arc::clone(&db);
            let expr = format!(
                "import_training_blocks({},{},{})",
                q(organisation),
                json_param(value),
                q(token),
            );
            let who = who.to_owned();
            async move { rpc(&db, &who, &expr).await }
        };
        let inspect = |job: &str, who: &str| {
            let db = Arc::clone(&db);
            let expr = format!("training_block_review({})", q(job));
            let who = who.to_owned();
            async move { rpc(&db, &who, &expr).await }
        };
        let edit = |job: &str, version: i64, action: &str, details: &Value, who: &str| {
            let db = Arc::clone(&db);
            let expr = format!(
                "review_training_block({},{version},{},{})",
                q(job),
                q(action),
                json_param(details),
            );
            let who = who.to_owned();
            async move { rpc(&db, &who, &expr).await }
        };
        let respond = |who: &str, job: &str, action: &str| {
            let db = Arc::clone(&db);
            let expr = format!("respond_to_training_block({},{})", q(job), q(action));
            let who = who.to_owned();
            async move { rpc(&db, &who, &expr).await }
        };
        let qualify = |job: &str, lecturer: &str, state: &str, who: &str| {
            let db = Arc::clone(&db);
            let expr = format!(
                "set_training_module_qualification({},{},{},'Fictional evidence reviewed')",
                q(job),
                q(lecturer),
                q(state),
            );
            let who = who.to_owned();
            async move { rpc(&db, &who, &expr).await }
        };
        // The native claim contract snapshots terms and uses the caller's retry key.
        let claim = |who: &str, job: &str, key: &str, version: &str| {
            let db = Arc::clone(&db);
            let expr = format!("claim_job({},{},{version})", q(job), q(key));
            let who = who.to_owned();
            async move { rpc(&db, &who, &expr).await }
        };
        let terms_version = |job: &str| {
            let db = Arc::clone(&db);
            let stmt = format!("select terms_version from public.jobs where id={}", q(job));
            async move { db.sql(&stmt).await }
        };
        let records = |job: &str| {
            let db = Arc::clone(&db);
            let stmt = format!(
                "select count(*) from public.job_claims where job_id={} and status='confirmed'",
                q(job),
            );
            async move { db.sql(&stmt).await }
        };
        // Compare exact operational and finance row counts through import and review.
        let side_effects = || {
            let db = Arc::clone(&db);
            async move {
                db.sql(
                    "select json_build_array(
                       (select count(*) from public.notifications),
                       (select count(*) from private.notification_email_outbox),
                       (select count(*) from private.notification_push_outbox),
                       (select count(*) from public.invoices),
                       (select count(*) from public.invoice_items),
                       (select count(*) from private.claim_revenue_ledger),
                       (select count(*) from private.accounting_customer_invoices),
                       (select count(*) from private.accounting_customer_payments)
                     )",
                )
                .await
            }
        };

        let input = fictional_package();
        let effects_before = side_effects().await?;
        let review = preview(&input, &admin, &company).await?;
        let review_blocks = review["blocks"]
            .as_array()
            .ok_or_else(|| QaError::new("expected review.blocks array"))?;
        assert_eq!(review_blocks.len(), 32);
        assert_eq!(review["internal_rows"], json!(80));
        let total_sessions: i64 = review_blocks
            .iter()
            .map(|b| b["session_count"].as_i64().unwrap_or(0))
            .sum();
        assert_eq!(total_sessions, 272);
        assert_eq!(
            review_blocks
                .iter()
                .filter(|b| b["provisional"] == json!(true))
                .count(),
            3
        );
        assert!(review_blocks.iter().all(|b| b["decision"] == json!("new")));
        for reviewer in [&peer_admin, &manager] {
            let permitted = preview(&input, reviewer, &company).await?;
            assert_json_eq(&permitted["blocks"], &review["blocks"]);
        }
        assert_eq!(db.sql("select count(*) from public.jobs").await?, "1");
        assert_err_matches(
            preview(&input, &first, &company).await.unwrap_err(),
            &["42501"],
        );
        let review_token = str_field(&review, "review_token")?.to_owned();
        assert_err_matches(
            import_blocks(&input, &review_token, &first, &company)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_err_matches(
            import_blocks(&input, &review_token, &admin, &other_company)
                .await
                .unwrap_err(),
            &["40001"],
        );
        let mut empty_sessions_input = input.clone();
        let mut bad_job1 = input["jobs"][1].clone();
        bad_job1["sessions"] = json!([]);
        empty_sessions_input["jobs"] = json!([input["jobs"][0].clone(), bad_job1]);
        assert_err_matches(
            preview(&empty_sessions_input, &admin, &company)
                .await
                .unwrap_err(),
            &["22023"],
        );
        let mut invalid = input.clone();
        invalid["jobs"][31]["sessions"][0]["ends_at"] =
            invalid["jobs"][31]["sessions"][0]["starts_at"].clone();
        assert_err_matches(
            import_blocks(&invalid, &review_token, &admin, &company)
                .await
                .unwrap_err(),
            &["22023", "40001"],
        );
        let mut incorrect_summer_offset = input.clone();
        incorrect_summer_offset["jobs"][16]["sessions"][0]["starts_at"] =
            json!("2041-07-01T08:00:00+01:00");
        assert_err_matches(
            preview(&incorrect_summer_offset, &admin, &company)
                .await
                .unwrap_err(),
            &["22023"],
        );
        assert_eq!(db.sql("select count(*) from public.jobs").await?, "1");

        let imported = import_blocks(&input, &review_token, &admin, &company).await?;
        assert_eq!(imported["imported"], json!(32));
        let retried = preview(&input, &admin, &company).await?;
        let retried_blocks = retried["blocks"]
            .as_array()
            .ok_or_else(|| QaError::new("expected retried.blocks array"))?;
        assert!(retried_blocks.iter().all(|block| {
            block["decision"] == json!("unchanged")
                && block["job_id"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty())
        }));
        let retried_token = str_field(&retried, "review_token")?.to_owned();
        assert_eq!(
            import_blocks(&input, &retried_token, &admin, &company).await?["imported"],
            json!(0)
        );
        assert_eq!(
            import_blocks(&input, &review_token, &admin, &company).await?["imported"],
            json!(0)
        );
        let input_jobs = input["jobs"]
            .as_array()
            .ok_or_else(|| QaError::new("expected input.jobs array"))?;
        let jobs: Vec<String> = input_jobs
            .iter()
            .map(|j| {
                let ext = j["external_id"].as_str()?;
                retried_blocks
                    .iter()
                    .find(|b| b["external_id"].as_str() == Some(ext))
                    .and_then(|b| b["job_id"].as_str())
                    .map(str::to_owned)
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| QaError::new("missing job_id in retried blocks"))?;
        assert_eq!(jobs.iter().collect::<BTreeSet<_>>().len(), 32);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where status='draft' and id<>{}",
                q(&unrelated)
            ))
            .await?,
            "32"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_sessions where job_id<>{}",
                q(&unrelated)
            ))
            .await?,
            "272"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where title={}",
                q(PARALLEL_TITLE)
            ))
            .await?,
            "2"
        );
        assert_eq!(db.sql("select count(*) from public.job_claims").await?, "0");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.training_block_internal_schedule where organisation_id={}",
                q(&company)
            ))
            .await?,
            "80"
        );
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='training_block.imported'")
                .await?,
            "32"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_sessions where job_id={} and starts_at='2041-01-07T07:00:00Z' and ends_at='2041-01-07T12:00:00Z'",
                q(&unrelated)
            ))
            .await?,
            "1"
        );
        assert_eq!(side_effects().await?, effects_before);

        // Exact persisted dates cross both offsets without synthesizing second Fridays.
        let schedule = |job: &str| {
            let db = Arc::clone(&db);
            let stmt = format!(
                "select json_agg(json_build_array(
                   to_char(starts_at at time zone 'UTC','YYYY-MM-DD HH24:MI'),
                   to_char(starts_at at time zone 'Europe/Berlin','YYYY-MM-DD HH24:MI'),
                   to_char(ends_at at time zone 'Europe/Berlin','HH24:MI')
                 ) order by starts_at)
                 from public.job_sessions where job_id={}",
                q(job),
            );
            async move { db.sql_json(&stmt).await }
        };
        let winter_val = schedule(&jobs[0]).await?;
        let summer_val = schedule(&jobs[16]).await?;
        let winter = winter_val
            .as_array()
            .ok_or_else(|| QaError::new("expected winter array"))?;
        let summer = summer_val
            .as_array()
            .ok_or_else(|| QaError::new("expected summer array"))?;
        assert_eq!(winter.len(), 9);
        assert_eq!(
            schedule(&jobs[1])
                .await?
                .as_array()
                .ok_or_else(|| QaError::new("expected job[1] array"))?
                .len(),
            8
        );
        assert_eq!(
            winter[0],
            json!(["2041-01-07 07:00", "2041-01-07 08:00", "13:00"])
        );
        assert_eq!(
            summer[0],
            json!(["2041-07-01 06:00", "2041-07-01 08:00", "13:00"])
        );
        for days in [winter, summer] {
            assert_eq!(days.iter().filter(|s| s[2] == json!("11:15")).count(), 1);
            assert_eq!(days[4][2], json!("11:15"));
            assert!(days[5..].iter().all(|s| s[2] == json!("13:00")));
        }
        assert_eq!(inspect(&jobs[0], &first).await?, Value::Null);
        assert_err_matches(
            db.actor(&first, "select source from private.training_block_imports")
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_err_matches(
            db.actor(
                &first,
                "select source from private.training_block_internal_schedule",
            )
            .await
            .unwrap_err(),
            &["42501"],
        );
        assert_err_matches(
            rpc(&db, &first, &format!("job_detail({})", q(&jobs[0])))
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_eq!(
            db.actor(
                &first,
                &format!("select count(*) from public.jobs where id={}", q(&jobs[0])),
            )
            .await?,
            "0"
        );
        assert_err_matches(
            db.sql(&format!(
                "set role anon; select public.preview_training_block_import({},{})",
                q(&company),
                json_param(&input),
            ))
            .await
            .unwrap_err(),
            &["42501"],
        );
        println!(
            "PASS fictional import preview, atomic rejection, exact term counts, private drafts and idempotent retry"
        );

        // A native course workspace exposes only its exact linked job, and only
        // when both the workspace and training job authorize the current reader.
        let source_course_run = db
            .sql(&format!(
                "select course_run_id from public.jobs where id={}",
                q(&jobs[0])
            ))
            .await?;
        let native_workspace = |reader: &str, projection: &str| {
            let db = Arc::clone(&db);
            let expr = format!(
                "course_workspace({},{})",
                q(&source_course_run),
                q(projection),
            );
            let reader = reader.to_owned();
            async move { rpc(&db, &reader, &expr).await }
        };
        assert_eq!(
            native_workspace(&admin, "browser_compact").await?["training_block_job_id"],
            json!(jobs[0])
        );
        assert_eq!(
            rpc(
                &db,
                &admin,
                &format!("course_workspace({})", q(&source_course_run)),
            )
            .await?["training_block_job_id"],
            json!(jobs[0])
        );
        assert_err_matches(
            native_workspace(&first, "browser_compact")
                .await
                .unwrap_err(),
            &["42501"],
        );

        let initial = inspect(&jobs[0], &admin).await?;
        let initial_version = initial["version"]
            .as_i64()
            .ok_or_else(|| QaError::new(format!("expected integer version in {initial}")))?;
        assert_eq!(initial["lecturer_fee_cents"], Value::Null);
        assert_eq!(initial["customer_fee_cents"], json!(CUSTOMER_PLAN));
        assert_eq!(initial["target_margin_cents"], json!(TARGET_MARGIN));
        assert_eq!(initial["lecturer_budget_cents"], json!(LECTURER_BUDGET));
        assert_eq!(initial["documents"][0]["path"], json!(doc_path));
        assert_eq!(initial["documents"][0]["document_version_id"], Value::Null);
        let native_version = db
            .sql(&format!(
                "select lifecycle_version from public.jobs where id={}",
                q(&jobs[0])
            ))
            .await?;
        assert_err_matches(
            rpc(
                &db,
                &admin,
                &format!(
                    "manage_job_offer({},'published',{native_version},{},'{{}}'::jsonb)",
                    q(&jobs[0]),
                    q(&random_uuid()),
                ),
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        let offered_document = json!({
            "sha256": doc_hash,
            "document_version_id": matched_version,
            "release_to_lecturers": false,
        });
        assert_err_matches(
            edit(
                &jobs[0],
                initial_version,
                "review",
                &json!({ "document_links": [offered_document] }),
                &admin,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        let mismatched_doc = merge_object(
            offered_document.clone(),
            json!({ "document_version_id": mismatched_version }),
        );
        assert_err_matches(
            edit(
                &jobs[0],
                initial_version,
                "review",
                &json!({ "document_links": [mismatched_doc] }),
                &admin,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        db.sql(&format!(
            "update public.documents set current_version_id={} where id={}",
            q(&matched_version),
            q(&document)
        ))
        .await?;
        assert_err_matches(
            edit(&jobs[0], initial_version, "publish", &json!({}), &admin)
                .await
                .unwrap_err(),
            &["22023"],
        );
        assert_err_matches(
            edit(&jobs[0], initial_version, "review", &approval, &first)
                .await
                .unwrap_err(),
            &["42501"],
        );
        edit(
            &jobs[0],
            initial_version,
            "review",
            &merge_object(
                approval.clone(),
                json!({
                    "title": REVIEWED_TITLE,
                    "document_links": [offered_document],
                }),
            ),
            &admin,
        )
        .await?;
        assert_err_matches(
            edit(&jobs[0], initial_version, "review", &approval, &admin)
                .await
                .unwrap_err(),
            &["40001"],
        );
        let mut revised_input = input.clone();
        revised_input["jobs"][0]["title"] = json!("Fictional title in an amended intake");
        let differences = preview(&revised_input, &admin, &company).await?;
        let diff_blocks = differences["blocks"]
            .as_array()
            .ok_or_else(|| QaError::new("expected differences.blocks array"))?;
        let diff_block = diff_blocks
            .iter()
            .find(|b| b["job_id"].as_str() == Some(jobs[0].as_str()))
            .ok_or_else(|| QaError::new("expected diff block for jobs[0]"))?;
        assert_eq!(diff_block["decision"], json!("changed"));
        let diff_token = str_field(&differences, "review_token")?.to_owned();
        assert_eq!(
            import_blocks(&revised_input, &diff_token, &admin, &company).await?["imported"],
            json!(0)
        );
        assert_eq!(
            inspect(&jobs[0], &admin).await?["title"],
            json!(REVIEWED_TITLE)
        );
        assert_eq!(side_effects().await?, effects_before);

        // Review and publication use separate versions, so review can never release an offer alone.
        let publish = |job: &str, details: Value| {
            let db = Arc::clone(&db);
            let admin = admin.clone();
            let job = job.to_owned();
            async move {
                let before = inspect(&job, &admin).await?;
                let before_ver = before["version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("expected before.version"))?;
                let payload = merge_object(json!({ "title": before["title"] }), details);
                edit(&job, before_ver, "review", &payload, &admin).await?;
                assert_eq!(
                    db.sql(&format!("select status from public.jobs where id={}", q(&job)))
                        .await?,
                    "draft"
                );
                let after = inspect(&job, &admin).await?;
                let after_ver = after["version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("expected after.version"))?;
                edit(&job, after_ver, "publish", &json!({}), &admin).await?;
                assert_eq!(
                    db.sql(&format!("select status from public.jobs where id={}", q(&job)))
                        .await?,
                    "published"
                );
                Ok::<(), QaError>(())
            }
        };

        let job0_ver = inspect(&jobs[0], &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected job0 version"))?;
        edit(&jobs[0], job0_ver, "publish", &json!({}), &admin).await?;
        publish(&jobs[1], approval.clone()).await?;
        publish(&jobs[2], approval.clone()).await?;
        publish(&jobs[4], approval.clone()).await?;
        let conditional = inspect(&jobs[3], &admin).await?;
        let conditional_ver = conditional["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected conditional.version"))?;
        let conditional_base_title = str_field(&conditional, "title")?.to_owned();
        edit(
            &jobs[3],
            conditional_ver,
            "review",
            &merge_object(json!({ "title": conditional_base_title }), approval.clone()),
            &admin,
        )
        .await?;
        let cond_ver2 = inspect(&jobs[3], &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected cond_ver2"))?;
        assert_err_matches(
            edit(&jobs[3], cond_ver2, "publish", &json!({}), &admin)
                .await
                .unwrap_err(),
            &["22023"],
        );
        let notice = "Unter Vorbehalt – Absage bis zu 1 Monat vorher möglich";
        let conditional_title = format!("{notice} · {conditional_base_title}");
        let cond_ver3 = inspect(&jobs[3], &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected cond_ver3"))?;
        edit(
            &jobs[3],
            cond_ver3,
            "review",
            &json!({ "title": conditional_title }),
            &admin,
        )
        .await?;
        let cond_ver4 = inspect(&jobs[3], &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected cond_ver4"))?;
        assert_err_matches(
            edit(&jobs[3], cond_ver4, "publish", &json!({}), &admin)
                .await
                .unwrap_err(),
            &["22023"],
        );
        let approval_desc = str_field(&approval, "description")?;
        publish(
            &jobs[3],
            merge_object(
                approval.clone(),
                json!({
                    "title": conditional_title,
                    "description": format!("{notice}\n\n{approval_desc}"),
                }),
            ),
        )
        .await?;
        qualify(&jobs[3], &first, "qualified", &admin).await?;
        let provisional_offer = inspect(&jobs[3], &first).await?;
        assert_eq!(provisional_offer["provisional"], json!(true));
        assert_eq!(provisional_offer["eligibility"], json!("interest"));
        assert!(
            str_field(&provisional_offer, "title")?.contains(notice),
            "expected notice in title"
        );
        assert!(
            str_field(&provisional_offer, "description")?.contains(notice),
            "expected notice in description"
        );
        respond(&first, &jobs[3], "interest").await?;
        assert_err_matches(
            respond(&first, &jobs[3], "reserve").await.unwrap_err(),
            &["42501"],
        );
        let job3_terms = terms_version(&jobs[3]).await?;
        assert_err_matches(
            claim(&first, &jobs[3], &random_uuid(), &job3_terms)
                .await
                .unwrap_err(),
            &["42501"],
        );
        let cond_ver5 = inspect(&jobs[3], &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected cond_ver5"))?;
        assert_err_matches(
            rpc(
                &db,
                &admin,
                &format!(
                    "confirm_training_block_assignment({},{},{cond_ver5},{},'Fictional instructor approval')",
                    q(&jobs[3]),
                    q(&first),
                    q(&random_uuid()),
                ),
            )
            .await
            .unwrap_err(),
            &["42501"],
        );
        assert_eq!(records(&jobs[3]).await?, "0");
        let cond_ver6 = inspect(&jobs[3], &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected cond_ver6"))?;
        edit(
            &jobs[3],
            cond_ver6,
            "withdraw",
            &json!({ "reason": "Fictional reservation cleared" }),
            &admin,
        )
        .await?;
        publish(
            &jobs[3],
            merge_object(
                approval.clone(),
                json!({
                    "title": conditional_base_title,
                    "clear_provisional": true,
                    "reason": "Fictional reservation cleared",
                }),
            ),
        )
        .await?;

        let offer = rpc(&db, &unqualified, &format!("job_detail({})", q(&jobs[0]))).await?;
        assert_eq!(offer["title"], json!(REVIEWED_TITLE));
        let offer_total = offer["total_amount"]
            .as_f64()
            .or_else(|| {
                offer["total_amount"]
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
            })
            .ok_or_else(|| QaError::new(format!("expected numeric total_amount in {offer}")))?;
        assert_eq!(offer_total, 2000.0);
        assert_eq!(offer["currency"], json!("EUR"));
        assert_eq!(offer["rate_unit"], json!("fixed_total"));
        assert_does_not_contain_any(
            &offer.to_string(),
            &[
                "Private fictional negotiation",
                "customer_fee_cents",
                "target_margin_cents",
                "lecturer_budget_cents",
                "commercial_internal",
                "internal_schedule",
                "fictional-internal-",
                "495107",
                "192409",
                "302698",
            ],
        );
        assert_err_matches(
            rpc(&db, &outsider, &format!("job_detail({})", q(&jobs[0])))
                .await
                .unwrap_err(),
            &["42501"],
        );
        let lecturer_review = inspect(&jobs[0], &unqualified).await?;
        assert_eq!(lecturer_review["lecturer_fee_cents"], json!(200_000));
        assert_eq!(lecturer_review["documents"], json!([]));
        assert_does_not_contain_any(
            &lecturer_review.to_string(),
            &[
                "fictional-internal",
                "Fictional source archive",
                "customer_fee_cents",
            ],
        );
        assert_err_matches(
            qualify(&jobs[0], &unqualified, "qualified", &unqualified)
                .await
                .unwrap_err(),
            &["42501"],
        );
        respond(&unqualified, &jobs[0], "interest").await?;
        assert_err_matches(
            respond(&unqualified, &jobs[0], "reserve")
                .await
                .unwrap_err(),
            &["42501"],
        );
        let job0_terms_check = terms_version(&jobs[0]).await?;
        assert_err_matches(
            claim(&unqualified, &jobs[0], &random_uuid(), &job0_terms_check)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_eq!(records(&jobs[0]).await?, "0");
        // An explicitly published native job can produce an in-app notice. The
        // import/review emitted none and this isolated suite has no delivery service.
        let effects_before_arr: Vec<Value> = serde_json::from_str(&effects_before)?;
        let effects_now_arr: Vec<Value> = serde_json::from_str(&side_effects().await?)?;
        assert_eq!(effects_now_arr[1..], effects_before_arr[1..]);
        println!("PASS explicit fee and provisional review, stale writes and lecturer privacy");

        // First delivery requires a management confirmation and proof that its sessions ended.
        for (index, person) in [&first, &competitor, &parallel].into_iter().enumerate() {
            let historical = &jobs[29 + index];
            publish(historical, approval.clone()).await?;
            qualify(historical, person, "qualified", &admin).await?;
            assert_err_matches(
                qualify(historical, person, "completed", &admin)
                    .await
                    .unwrap_err(),
                &["22023", "42501"],
            );
            let hist_terms = terms_version(historical).await?;
            assert_err_matches(
                claim(person, historical, &random_uuid(), &hist_terms)
                    .await
                    .unwrap_err(),
                &["42501"],
            );
            respond(person, historical, "reserve").await?;
            assert_eq!(records(historical).await?, "0");
            let request = random_uuid();
            let version = inspect(historical, &admin).await?["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("expected historical.version"))?;
            let manual_expr = format!(
                "confirm_training_block_assignment({},{},{version},{},'Fictional first assignment approved')",
                q(historical),
                q(person),
                q(&request),
            );
            let assigned = rpc(&db, &admin, &manual_expr).await?;
            assert_eq!(assigned["status"], json!("confirmed"));
            assert_json_eq(&rpc(&db, &admin, &manual_expr).await?, &assigned);
            assert_eq!(records(historical).await?, "1");
            assert_err_matches(
                qualify(historical, person, "completed", &admin)
                    .await
                    .unwrap_err(),
                &["22023", "42501"],
            );
            let assigned_claim_id = str_field(&assigned, "claim_id")?.to_owned();
            // Simulate elapsed teaching in this disposable database after a real confirmation.
            db.sql(&format!(
                "update public.job_sessions set starts_at=starts_at-interval '60 years',ends_at=ends_at-interval '60 years'
                   where job_id={};
                 update public.assignment_sessions set starts_at=starts_at-interval '60 years',ends_at=ends_at-interval '60 years'
                   where claim_id={};",
                q(historical),
                q(&assigned_claim_id),
            ))
            .await?;
            qualify(historical, person, "completed", &admin).await?;
        }

        let key_one = random_uuid();
        let key_two = random_uuid();
        let version = terms_version(&jobs[0]).await?;
        let requests = [
            (first.clone(), key_one),
            (competitor.clone(), key_two),
        ];
        let (res_a, res_b) = tokio::join!(
            claim(&requests[0].0, &jobs[0], &requests[0].1, &version),
            claim(&requests[1].0, &jobs[0], &requests[1].1, &version),
        );
        let results = [res_a?, res_b?];
        let winning_index = results
            .iter()
            .position(|result| result["status"] == json!("confirmed"))
            .expect("expected one confirmed claim");
        assert_eq!(
            results
                .iter()
                .filter(|result| result["status"] == json!("confirmed"))
                .count(),
            1
        );
        assert_eq!(records(&jobs[0]).await?, "1");
        let winner = &results[winning_index];
        let winner_claim_id = str_field(winner, "claim_id")?.to_owned();
        let (winner_id, winner_key) = (&requests[winning_index].0, &requests[winning_index].1);
        assert_json_eq(
            &claim(winner_id, &jobs[0], winner_key, &version).await?,
            winner,
        );
        assert_eq!(
            native_workspace(winner_id, "browser").await?["training_block_job_id"],
            json!(jobs[0])
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                q(&winner_claim_id)
            ))
            .await?,
            "9"
        );
        assert_eq!(
            db.sql(&format!(
                "select total_amount::numeric=2000 and currency='EUR' and rate_unit='fixed_total' and terms_version={version}
                 from public.job_claims where id={}",
                q(&winner_claim_id)
            ))
            .await?,
            "t"
        );
        let job0_ver2 = inspect(&jobs[0], &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected job0_ver2"))?;
        assert_err_matches(
            edit(
                &jobs[0],
                job0_ver2,
                "review",
                &json!({ "lecturer_fee_cents": 138_000 }),
                &admin,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        assert_eq!(
            db.sql(&format!(
                "select total_amount::numeric=2000 from public.job_claims where id={}",
                q(&winner_claim_id)
            ))
            .await?,
            "t"
        );
        let other_lecturer = &requests[1 - winning_index].0;
        // File authorization is checked through the gateway's underlying native tables.
        let count_readable_file_version = |who: &str| {
            let db = Arc::clone(&db);
            let stmt = format!(
                "select count(*) from public.document_versions where id={}",
                q(&matched_version)
            );
            let who = who.to_owned();
            async move { db.actor(&who, &stmt).await }
        };
        assert_eq!(count_readable_file_version(winner_id).await?, "0");
        let job0_ver3 = inspect(&jobs[0], &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected job0_ver3"))?;
        assert_err_matches(
            edit(
                &jobs[0],
                job0_ver3,
                "review",
                &json!({
                    "document_links": [merge_object(
                        offered_document.clone(),
                        json!({ "release_to_lecturers": true })
                    )]
                }),
                &admin,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        let job0_ver4 = inspect(&jobs[0], &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected job0_ver4"))?;
        edit(
            &jobs[0],
            job0_ver4,
            "review",
            &json!({
                "document_links": [merge_object(
                    offered_document.clone(),
                    json!({
                        "release_to_lecturers": true,
                        "confirm_current_version": true,
                    })
                )]
            }),
            &admin,
        )
        .await?;
        assert_eq!(count_readable_file_version(winner_id).await?, "1");
        assert_eq!(count_readable_file_version(other_lecturer).await?, "0");
        assert_json_eq(
            &inspect(&jobs[0], winner_id).await?["documents"],
            &json!([{
                "name": DOCUMENT_NAME,
                "document_id": document,
                "document_version_id": matched_version,
            }]),
        );
        // The same version is reachable via the first job. That does not reveal
        // a private association on an unassigned offer reusing those bytes.
        let second_document_job = &jobs[4];
        let set_second_document_release = |released: bool| {
            let admin = admin.clone();
            let job = second_document_job.clone();
            let offered_doc = offered_document.clone();
            async move {
                let ver = inspect(&job, &admin).await?["version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("expected second_document_job version"))?;
                edit(
                    &job,
                    ver,
                    "review",
                    &json!({
                        "document_links": [merge_object(
                            offered_doc,
                            json!({
                                "release_to_lecturers": released,
                                "confirm_current_version": released,
                            })
                        )]
                    }),
                    &admin,
                )
                .await
            }
        };
        set_second_document_release(false).await?;
        assert_eq!(
            inspect(second_document_job, winner_id).await?["documents"],
            json!([])
        );
        set_second_document_release(true).await?;
        assert_eq!(
            inspect(second_document_job, winner_id).await?["documents"],
            json!([])
        );
        set_second_document_release(false).await?;

        db.sql(&format!(
            "update public.documents set current_version_id={} where id={}",
            q(&mismatched_version),
            q(&document)
        ))
        .await?;
        assert_eq!(count_readable_file_version(winner_id).await?, "0");
        assert_eq!(
            db.actor(
                other_lecturer,
                &format!(
                    "select count(*) from public.job_claims where id={}",
                    q(&winner_claim_id)
                ),
            )
            .await?,
            "0"
        );
        assert_eq!(
            db.actor(
                other_lecturer,
                &format!(
                    "select count(*) from public.assignment_sessions where claim_id={}",
                    q(&winner_claim_id)
                ),
            )
            .await?,
            "0"
        );

        let overlapping = [&jobs[1], &jobs[2]];
        let (v0, v1) = tokio::join!(terms_version(overlapping[0]), terms_version(overlapping[1]));
        let versions = [v0?, v1?];
        let (o0, o1) = tokio::join!(
            claim(&parallel, overlapping[0], &random_uuid(), &versions[0]),
            claim(&parallel, overlapping[1], &random_uuid(), &versions[1]),
        );
        let overlap_results = [o0?, o1?];
        assert_eq!(
            overlap_results
                .iter()
                .filter(|r| r["status"] == json!("confirmed"))
                .count(),
            1
        );
        assert_eq!(
            overlap_results
                .iter()
                .filter(|r| r["status"] == json!("conflict"))
                .count(),
            1
        );
        let accepted_index = overlap_results
            .iter()
            .position(|r| r["status"] == json!("confirmed"))
            .expect("expected one confirmed overlapping claim");
        assert_eq!(records(overlapping[accepted_index]).await?, "1");
        assert_eq!(records(overlapping[1 - accepted_index]).await?, "0");
        let job4_terms = terms_version(&jobs[4]).await?;
        assert_eq!(
            claim(winner_id, &jobs[4], &random_uuid(), &job4_terms).await?["status"],
            json!("confirmed"),
            "Matching dates do not conflict when every actual session is disjoint"
        );

        // Restore the verified current version so the other assignment again gives
        // access to the bytes. This confirmed assignment still needs its own release.
        db.sql(&format!(
            "update public.documents set current_version_id={} where id={}",
            q(&matched_version),
            q(&document)
        ))
        .await?;
        assert_eq!(count_readable_file_version(winner_id).await?, "1");
        assert_eq!(
            inspect(second_document_job, winner_id).await?["documents"],
            json!([])
        );
        set_second_document_release(true).await?;
        assert_json_eq(
            &inspect(second_document_job, winner_id).await?["documents"],
            &json!([{
                "name": DOCUMENT_NAME,
                "document_id": document,
                "document_version_id": matched_version,
            }]),
        );
        println!(
            "PASS reused exact training-document version requires a release and confirmation on the requested offer"
        );

        qualify(&jobs[3], other_lecturer, "revoked", &admin).await?;
        let job3_terms_revoked = terms_version(&jobs[3]).await?;
        assert_err_matches(
            claim(other_lecturer, &jobs[3], &random_uuid(), &job3_terms_revoked)
                .await
                .unwrap_err(),
            &["42501"],
        );
        let cond_ver7 = inspect(&jobs[3], &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected cond_ver7"))?;
        edit(
            &jobs[3],
            cond_ver7,
            "withdraw",
            &json!({ "reason": "Fictional offer withdrawn after review" }),
            &admin,
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id={}",
                q(&jobs[3])
            ))
            .await?,
            "draft"
        );
        assert_eq!(inspect(&jobs[3], &unqualified).await?, Value::Null);
        let effects_after_withdraw: Vec<Value> = serde_json::from_str(&side_effects().await?)?;
        assert_eq!(effects_after_withdraw[1..], effects_before_arr[1..]);

        let participant_link = random_uuid();
        db.sql(&format!(
            "update auth.users set email_confirmed_at=clock_timestamp() where id={out};
             insert into private.company_participant_link_requests
               (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
               select {plink},{comp},{adm},{req},
                 luminovia_user_id,id,'accepted',clock_timestamp()+interval '1 day'
               from public.profiles where id={out};
             insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
               values ({comp},{out},'active',{plink},{adm},clock_timestamp());
             insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
               values ({crun},{out},'enrolled',{adm});",
            out = q(&outsider),
            plink = q(&participant_link),
            comp = q(&company),
            adm = q(&admin),
            req = q(&random_uuid()),
            crun = q(&source_course_run),
        ))
        .await?;
        let learner_workspace = native_workspace(&outsider, "browser_compact").await?;
        assert_eq!(learner_workspace["access"]["learner"], json!(true));
        assert!(learner_workspace.get("training_block_job_id").is_none());
        assert_eq!(inspect(&jobs[0], &outsider).await?, Value::Null);
        println!(
            "PASS only workspace management and its confirmed lecturer receive the linked native training job ID"
        );

        // The handover uses the existing confirmed booking and the replacement's
        // current qualification. A rejected request leaves the original intact.
        qualify(&jobs[0], other_lecturer, "qualified", &admin).await?;
        qualify(&jobs[0], other_lecturer, "completed", &admin).await?;
        db.sql(&format!(
            "update public.profiles set display_name='Fictional replacement candidate'
             where id in ({},{})",
            q(other_lecturer),
            q(&unqualified),
        ))
        .await?;
        let lifecycle = rpc(&db, &admin, &format!("job_lifecycle({})", q(&jobs[0]))).await?;
        let replaceable = lifecycle["replaceable_claim_ids"]
            .as_array()
            .ok_or_else(|| QaError::new("expected lifecycle.replaceable_claim_ids array"))?;
        assert!(
            replaceable
                .iter()
                .any(|id| id.as_str() == Some(&winner_claim_id))
        );
        let replacement_candidates = rpc(
            &db,
            &admin,
            &format!(
                "job_replacement_candidates({},'Fictional replacement candidate')",
                q(&winner_claim_id)
            ),
        )
        .await?;
        let candidates_arr = replacement_candidates
            .as_array()
            .ok_or_else(|| QaError::new("expected replacementCandidates array"))?;
        let qualified_candidate = candidates_arr
            .iter()
            .find(|c| c["id"].as_str() == Some(other_lecturer.as_str()))
            .ok_or_else(|| QaError::new("expected qualifiedCandidate"))?;
        let unqualified_candidate = candidates_arr
            .iter()
            .find(|c| c["id"].as_str() == Some(unqualified.as_str()))
            .ok_or_else(|| QaError::new("expected unqualifiedCandidate"))?;
        assert_eq!(qualified_candidate["eligibility"], json!("eligible"));
        assert_eq!(unqualified_candidate["eligibility"], json!("not_eligible"));

        let replacement_request = random_uuid();
        let lifecycle_version = lifecycle["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected lifecycle.version"))?;
        let qualified_terms_ver = qualified_candidate["terms_version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected qualifiedCandidate.terms_version"))?;
        let unqualified_terms_ver = unqualified_candidate["terms_version"]
            .as_i64()
            .ok_or_else(|| QaError::new("expected unqualifiedCandidate.terms_version"))?;
        let replace_lecturer =
            |who: &str, candidate_id: &str, key: &str, quote: i64, job_version: i64| {
                let db = Arc::clone(&db);
                let expr = format!(
                    "replace_job_lecturer({},{},{quote},{job_version},{},'Fictional reviewed handover')",
                    q(&winner_claim_id),
                    q(candidate_id),
                    q(key),
                );
                let who = who.to_owned();
                async move { rpc(&db, &who, &expr).await }
            };
        assert_err_matches(
            replace_lecturer(
                winner_id,
                other_lecturer,
                &replacement_request,
                qualified_terms_ver,
                lifecycle_version,
            )
            .await
            .unwrap_err(),
            &["42501"],
        );
        assert_eq!(
            replace_lecturer(
                &admin,
                &unqualified,
                &random_uuid(),
                unqualified_terms_ver,
                lifecycle_version,
            )
            .await?["status"],
            json!("not_eligible")
        );
        assert_eq!(
            replace_lecturer(
                &admin,
                other_lecturer,
                &replacement_request,
                qualified_terms_ver,
                lifecycle_version - 1,
            )
            .await?["status"],
            json!("terms_changed")
        );
        assert_eq!(
            replace_lecturer(
                &admin,
                other_lecturer,
                &replacement_request,
                qualified_terms_ver - 1,
                lifecycle_version,
            )
            .await?["status"],
            json!("terms_changed")
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.training_block_assignment_approvals
                 where request_id={}",
                q(&replacement_request)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id={}",
                q(&winner_claim_id)
            ))
            .await?,
            "confirmed"
        );
        let replacement = replace_lecturer(
            &admin,
            other_lecturer,
            &replacement_request,
            qualified_terms_ver,
            lifecycle_version,
        )
        .await?;
        assert_eq!(replacement["status"], json!("confirmed"));
        assert_json_eq(
            &replace_lecturer(
                &admin,
                other_lecturer,
                &replacement_request,
                qualified_terms_ver,
                lifecycle_version,
            )
            .await?,
            &replacement,
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id={}",
                q(&winner_claim_id)
            ))
            .await?,
            "cancelled"
        );
        let replacement_claim_id = str_field(&replacement, "claim_id")?.to_owned();
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions
                 where claim_id={} and released_at is null",
                q(&replacement_claim_id)
            ))
            .await?,
            "9"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events
                 where resource_id={} and action='assignment.lecturer_replaced'",
                q(&jobs[0])
            ))
            .await?,
            "1"
        );
        println!("PASS training lecturer replacement enforces qualification, atomic rollback, and replay");

        println!(
            "PASS first delivery review, completed experience, role isolation, immutable fees, competing claims and retries"
        );
        Ok(())
    })
    .await
    .expect("db_training_block_import failed");
}
