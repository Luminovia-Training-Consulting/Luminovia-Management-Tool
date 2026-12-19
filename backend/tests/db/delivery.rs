//! Real disposable PostgreSQL delivery evidence, permissions and concurrency.
//! Ported from `scripts/delivery-db-tests.mjs`.

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::format_utc_millis;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

#[derive(Clone)]
struct AssignmentFixture {
    claim: String,
    session: String,
    start: String,
    end: String,
    start_ms: i64,
}

fn utc_day_9am_ms(year: i16, day_index: i64) -> Result<i64, QaError> {
    let base: jiff::Timestamp = format!("{year:04}-01-01T09:00:00Z")
        .parse()
        .map_err(|e| QaError::new(format!("Invalid UTC date: {e}")))?;
    Ok(base.as_millisecond() + day_index * 86_400_000)
}

fn draft_payload(f: &AssignmentFixture, extra: Value) -> Value {
    let mut base = json!({
        "outcome": "completed",
        "actual_start": f.start,
        "actual_end": f.end,
        "time_zone": "Europe/Berlin",
        "notes": "Fictional internal delivery notes",
        "correction_reason": "",
    });
    if let (Some(base_obj), Some(extra_obj)) = (base.as_object_mut(), extra.as_object()) {
        for (k, v) in extra_obj {
            base_obj.insert(k.clone(), v.clone());
        }
    }
    base
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[String],
    aal: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            aal,
            &format!("select public.{name}({})", args.join(",")),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn save_draft(
    db: &TestDatabase,
    f: &AssignmentFixture,
    payload: Value,
    version: i64,
    who: &str,
) -> Result<Value, QaError> {
    let key = random_uuid();
    rpc(
        db,
        who,
        "save_delivery_draft",
        &[
            q(&f.session),
            version.to_string(),
            format!("{}::jsonb", q(&payload.to_string())),
            q(&key),
        ],
        "aal1",
    )
    .await
}

async fn submit_delivery(
    db: &TestDatabase,
    f: &AssignmentFixture,
    version: i64,
    key: &str,
    who: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "submit_delivery",
        &[q(&f.session), version.to_string(), q(key)],
        "aal1",
    )
    .await
}

async fn review_delivery(
    db: &TestDatabase,
    f: &AssignmentFixture,
    version: i64,
    action: &str,
    note: &str,
    who: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let key = random_uuid();
    rpc(
        db,
        who,
        "review_delivery",
        &[
            q(&f.session),
            version.to_string(),
            q(action),
            q(note),
            q(&key),
        ],
        aal,
    )
    .await
}

async fn list_sessions(
    db: &TestDatabase,
    who: &str,
    scope: &str,
    aal: &str,
) -> Result<Value, QaError> {
    rpc(db, who, "delivery_sessions", &[q(scope)], aal).await
}

async fn create_assignment(
    db: &TestDatabase,
    day: &mut i64,
    who: &str,
    organisation: &str,
    future: bool,
    retained: bool,
) -> Result<AssignmentFixture, QaError> {
    let template = random_uuid();
    let run = random_uuid();
    let job = random_uuid();
    let claim = random_uuid();
    let session = random_uuid();

    let day_offset = *day - 1;
    *day += 1;
    let start_ms = utc_day_9am_ms(if future { 2039 } else { 2001 }, day_offset)?;
    let start = format_utc_millis(start_ms)?;
    let end = format_utc_millis(start_ms + 3_600_000)?;

    db.sql(&format!(
        "insert into public.course_templates(id,title) values({},'Fictional delivery course');
      insert into public.course_runs(id,template_id,organisation_id) values({},{},{});
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,amount,currency,rate_unit,total_amount,terms) values({},{},'Fictional delivery block','Fictional delivery customer','online','filled','https://example.invalid/class',100,'AUD','fixed_total',100,'Immutable fictional deal');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values({},{},{},{},100,'AUD','fixed_total',100,'Immutable fictional deal',1);
      insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values({},{},{},{},{});",
        q(&template),
        q(&run),
        q(&template),
        q(organisation),
        q(&job),
        q(&run),
        q(&claim),
        q(&job),
        q(who),
        q(&random_uuid()),
        q(&session),
        q(&claim),
        q(who),
        q(&start),
        q(&end),
    ))
    .await?;

    if retained {
        db.sql(&format!(
            "insert into private.delivery_records(session_id) values({});",
            q(&session)
        ))
        .await?;
    }

    Ok(AssignmentFixture {
        claim,
        session,
        start,
        end,
        start_ms,
    })
}

fn assert_err_matches(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

#[tokio::test]
async fn db_delivery() {
    if !require_portal_test_mode("db_delivery") {
        return;
    }

    with_default_test_database("delivery", |db| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let client = random_uuid();
        let other_client = random_uuid();
        let suspended = random_uuid();
        let org = random_uuid();
        let foreign_org = random_uuid();
        let mut checks = 0_usize;

        let users_sql = [&teacher, &peer, &admin, &client, &other_client, &suspended]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
               values {users_sql};
    insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin'),({},'client'),({},'client'),({},'lecturer');
    insert into public.organisations(id,name) values({},'Fictional delivery customer'),({},'Fictional isolated customer');
    insert into public.client_organisation_memberships(user_id,organisation_id) values({},{}),({},{});",
            q(&teacher),
            q(&peer),
            q(&admin),
            q(&client),
            q(&other_client),
            q(&suspended),
            q(&org),
            q(&foreign_org),
            q(&client),
            q(&org),
            q(&other_client),
            q(&foreign_org),
        ))
        .await?;

        let mut day = 1_i64;
        let a = create_assignment(&db, &mut day, &teacher, &org, false, true).await?;
        let b = create_assignment(&db, &mut day, &teacher, &org, false, true).await?;
        let foreign = create_assignment(&db, &mut day, &peer, &foreign_org, false, true).await?;
        let future = create_assignment(&db, &mut day, &teacher, &org, true, true).await?;

        // Check 1
        {
            for table in [
                "delivery_records",
                "delivery_submissions",
                "delivery_events",
                "delivery_operations",
            ] {
                assert_eq!(
                    db.sql(&format!(
                        "select relrowsecurity from pg_class where oid='private.{table}'::regclass"
                    ))
                    .await?,
                    "t"
                );
                assert_err_matches(
                    db.actor(&teacher, &format!("select * from private.{table}"))
                        .await,
                    "permission denied",
                );
            }
            assert_eq!(
                db.sql("select has_function_privilege('anon','public.delivery_sessions(text,timestamptz,uuid,integer)','execute')").await?,
                "f"
            );
            assert_err_matches(
                rpc(&db, &peer, "delivery_history", &[q(&a.session)], "aal1").await,
                "42501",
            );
            assert_err_matches(
                list_sessions(&db, &peer, "management", "aal1").await,
                "42501",
            );
            assert_eq!(
                list_sessions(&db, &admin, "management", "aal1").await?["items"]
                    .as_array()
                    .expect("items array")
                    .len(),
                4
            );
            assert_eq!(
                list_sessions(&db, &teacher, "own", "aal1").await?["items"]
                    .as_array()
                    .expect("items array")
                    .len(),
                3
            );
            assert_eq!(
                list_sessions(&db, &client, "customer", "aal1").await?["items"]
                    .as_array()
                    .expect("items array")
                    .len(),
                0
            );
            checks += 1;
            println!("PASS Private tables and anonymous/foreign session reads are denied; admin sees authorized scope");
        }

        // Check 2
        {
            for payload in [
                draft_payload(&a, json!({ "user_id": peer })),
                draft_payload(&a, json!({ "actual_end": a.start })),
                draft_payload(&a, json!({ "actual_start": "infinity" })),
                draft_payload(&a, json!({ "time_zone": "Invalid/Zone" })),
                draft_payload(&a, json!({ "outcome": "partial", "notes": "" })),
                draft_payload(&a, json!({ "outcome": "cancelled" })),
            ] {
                assert_err_matches(save_draft(&db, &a, payload, 0, &teacher).await, "22023");
            }
            assert_err_matches(
                save_draft(&db, &a, draft_payload(&a, json!({})), 0, &peer).await,
                "42501",
            );
            let saved = save_draft(&db, &a, draft_payload(&a, json!({})), 0, &teacher).await?;
            assert_eq!(saved["version"], 1);
            assert_eq!(saved["draft"]["notes"], "Fictional internal delivery notes");
            checks += 1;
            println!("PASS Own draft persists, forged identities/unknown fields and actual times reject");
        }

        // Check 3
        let submission: String;
        {
            let key = random_uuid();
            let submitted = submit_delivery(&db, &a, 1, &key, &teacher).await?;
            submission = submitted["submission"]["id"]
                .as_str()
                .expect("submission id")
                .to_owned();
            assert_eq!(submitted["status"], "submitted");
            assert_eq!(submitted["actual_minutes"].as_f64(), Some(60.0));
            assert_eq!(submit_delivery(&db, &a, 1, &key, &teacher).await?, submitted);
            assert_err_matches(submit_delivery(&db, &a, 2, &key, &teacher).await, "22023");
            assert_err_matches(
                save_draft(&db, &a, draft_payload(&a, json!({})), 2, &teacher).await,
                "22023",
            );
            assert_err_matches(
                db.sql(&format!(
                    "update private.delivery_submissions set notes='tampered' where id={}",
                    q(&submission)
                ))
                .await,
                "55000",
            );
            assert_err_matches(
                db.sql(&format!(
                    "delete from private.delivery_submissions where id={}",
                    q(&submission)
                ))
                .await,
                "55000",
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where kind='delivery_submitted' and resource_id in(select id from private.delivery_events where session_id={})",
                    q(&a.session)
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Immutable submission, exact response-loss retry and request-key conflict");
        }

        // Check 4
        {
            assert_err_matches(
                review_delivery(&db, &a, 2, "confirm", "", &peer, "aal1").await,
                "42501",
            );
            let (r1, r2) = tokio::join!(
                review_delivery(
                    &db,
                    &a,
                    2,
                    "confirm",
                    "Reviewed fictional evidence",
                    &admin,
                    "aal1",
                ),
                review_delivery(
                    &db,
                    &a,
                    2,
                    "confirm",
                    "Reviewed fictional evidence",
                    &admin,
                    "aal1",
                ),
            );
            let results = [r1, r2];
            assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
            let rejected = results
                .into_iter()
                .find_map(Result::err)
                .expect("expected one rejected review");
            assert!(
                rejected.matches("PT409"),
                "expected PT409, got {rejected}"
            );
            let sessions = list_sessions(&db, &teacher, "own", "aal1").await?;
            let confirmed = sessions["items"]
                .as_array()
                .expect("items array")
                .iter()
                .find(|r| r["session_id"].as_str() == Some(&a.session))
                .expect("confirmed session present");
            assert_eq!(confirmed["status"], "confirmed");
            assert_eq!(confirmed["version"], 3);
            checks += 1;
            println!("PASS Review requires independent current manager and permission; one simultaneous CAS winner");
        }

        // Check 5
        let invoice = random_uuid();
        let invoice_before: String;
        {
            let document = random_uuid();
            let version = random_uuid();
            let request = random_uuid();
            db.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values({},{},{},'personal','invoice','Fictional invoice.pdf','application/pdf',100,'clean',{});
        insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values({},{},{},{},1,{},'Fictional invoice.pdf','application/pdf',100,{},'clean');
        update public.documents set current_version_id={} where id={};
        insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id) values({},{},'FICTIONAL-DELIVERY-001','2001-01-01','2001-02-01','AUD',100,{},{});
        insert into public.invoice_items(invoice_id,claim_id) values({},{});",
                q(&document),
                q(&teacher),
                q(&teacher),
                q(&request),
                q(&version),
                q(&document),
                q(&teacher),
                q(&request),
                q(&format!("fictional-delivery/{version}")),
                q(&"b".repeat(64)),
                q(&version),
                q(&document),
                q(&invoice),
                q(&teacher),
                q(&version),
                q(&random_uuid()),
                q(&invoice),
                q(&a.claim),
            ))
            .await?;
            invoice_before = db
                .sql(&format!(
                    "select to_jsonb(i)::text from public.invoices i where id={}",
                    q(&invoice)
                ))
                .await?;
            assert_eq!(
                rpc(&db, &teacher, "delivery_session", &[q(&a.session)], "aal1").await?
                    ["invoice_id"],
                json!(invoice)
            );
            assert!(
                rpc(&db, &client, "delivery_session", &[q(&a.session)], "aal1").await?
                    ["invoice_id"]
                    .is_null()
            );
            checks += 1;
            println!("PASS Delivery links an existing immutable invoice without altering its amount or PDF");
        }

        // Check 6
        {
            let visible_resp = list_sessions(&db, &client, "customer", "aal1").await?;
            let visible = visible_resp["items"].as_array().expect("items array");
            assert_eq!(visible.len(), 1);
            assert!(visible[0]["draft"].is_null());
            assert!(visible[0]["submission"]["notes"].is_null());
            assert!(visible[0]["invoice_id"].is_null());
            assert_eq!(
                list_sessions(&db, &other_client, "customer", "aal1").await?["items"]
                    .as_array()
                    .expect("items array")
                    .len(),
                0
            );
            assert_err_matches(
                rpc(
                    &db,
                    &other_client,
                    "confirm_customer_delivery",
                    &[q(&a.session), "3".to_owned(), q(&random_uuid())],
                    "aal1",
                )
                .await,
                "42501",
            );
            let key = random_uuid();
            let result = rpc(
                &db,
                &client,
                "confirm_customer_delivery",
                &[q(&a.session), "3".to_owned(), q(&key)],
                "aal1",
            )
            .await?;
            assert_eq!(result["customer_confirmed"], true);
            assert_eq!(result["version"], 4);
            assert_eq!(
                rpc(
                    &db,
                    &client,
                    "confirm_customer_delivery",
                    &[q(&a.session), "3".to_owned(), q(&key)],
                    "aal1",
                )
                .await?,
                result
            );
            let history = rpc(&db, &client, "delivery_history", &[q(&a.session)], "aal1").await?;
            assert!(history["submissions"][0]["notes"].is_null());
            assert!(
                history["events"]
                    .as_array()
                    .expect("events array")
                    .iter()
                    .all(|e| e["note"].is_null())
            );
            assert!(!history.to_string().contains("internal"));
            checks += 1;
            println!("PASS Customer confirms only own organisation without internal notes or finance");
        }

        // Check 7
        {
            review_delivery(
                &db,
                &a,
                4,
                "request_correction",
                "Please explain fictional interruption",
                &admin,
                "aal1",
            )
            .await?;
            assert_err_matches(
                save_draft(&db, &a, draft_payload(&a, json!({})), 5, &teacher).await,
                "22023",
            );
            let corrected_end = format_utc_millis(a.start_ms + 1_800_000)?;
            save_draft(
                &db,
                &a,
                draft_payload(
                    &a,
                    json!({
                        "outcome": "partial",
                        "actual_end": corrected_end,
                        "correction_reason": "Corrected actual teaching time",
                    }),
                ),
                5,
                &teacher,
            )
            .await?;
            let corrected = submit_delivery(&db, &a, 6, &random_uuid(), &teacher).await?;
            assert_eq!(corrected["submission"]["revision"], 2);
            assert_eq!(corrected["actual_minutes"].as_f64(), Some(30.0));
            let history = rpc(&db, &teacher, "delivery_history", &[q(&a.session)], "aal1").await?;
            let submissions = history["submissions"].as_array().expect("submissions array");
            assert_eq!(submissions.len(), 2);
            assert_eq!(submissions[1]["id"], json!(submission));
            assert_eq!(submissions[1]["outcome"], "completed");
            assert!(
                history["events"]
                    .as_array()
                    .expect("events array")
                    .iter()
                    .any(|e| {
                        e["action"] == "confirmed"
                            && e["submission_id"].as_str() == Some(&submission)
                    })
            );
            assert_eq!(
                list_sessions(&db, &client, "customer", "aal1").await?["items"]
                    .as_array()
                    .expect("items array")
                    .len(),
                0
            );
            review_delivery(
                &db,
                &a,
                7,
                "confirm",
                "Reviewed fictional evidence",
                &admin,
                "aal1",
            )
            .await?;
            let sessions = list_sessions(&db, &teacher, "own", "aal1").await?;
            let row = sessions["items"]
                .as_array()
                .expect("items array")
                .iter()
                .find(|r| r["session_id"].as_str() == Some(&a.session))
                .expect("a session present");
            assert_eq!(row["customer_confirmed"], false);
            checks += 1;
            println!("PASS Correction has reason, new revision and original approved evidence survives");
        }

        // Check 8
        {
            save_draft(
                &db,
                &b,
                draft_payload(
                    &b,
                    json!({
                        "outcome": "cancelled",
                        "actual_start": null,
                        "actual_end": null,
                        "notes": "Customer cancelled fictional class",
                    }),
                ),
                0,
                &teacher,
            )
            .await?;
            let cancelled = submit_delivery(&db, &b, 1, &random_uuid(), &teacher).await?;
            assert_eq!(cancelled["actual_minutes"], 0);
            assert_eq!(cancelled["submission"]["outcome"], "cancelled");
            review_delivery(
                &db,
                &b,
                2,
                "dispute",
                "Please verify fictional cancellation",
                &admin,
                "aal1",
            )
            .await?;
            save_draft(
                &db,
                &b,
                draft_payload(
                    &b,
                    json!({
                        "outcome": "interrupted",
                        "notes": "Fictional connection interruption",
                        "correction_reason": "Partial teaching did take place",
                    }),
                ),
                3,
                &teacher,
            )
            .await?;
            assert_eq!(
                submit_delivery(&db, &b, 4, &random_uuid(), &teacher).await?["submission"]
                    ["outcome"],
                "interrupted"
            );
            assert_err_matches(
                review_delivery(&db, &b, 5, "request_correction", "x", &admin, "aal1").await,
                "22023",
            );
            checks += 1;
            println!("PASS Partial, cancelled and interrupted outcomes retain truthful actual minutes");
        }

        // Check 9
        {
            let f = create_assignment(&db, &mut day, &teacher, &org, false, true).await?;
            let (w1, w2) = tokio::join!(
                save_draft(&db, &f, draft_payload(&f, json!({})), 0, &teacher),
                save_draft(&db, &f, draft_payload(&f, json!({})), 0, &teacher),
            );
            let writes = [w1, w2];
            assert_eq!(writes.iter().filter(|r| r.is_ok()).count(), 1);
            let rejected = writes
                .into_iter()
                .find_map(Result::err)
                .expect("expected one rejected write");
            assert!(
                rejected.matches("PT409"),
                "expected PT409, got {rejected}"
            );
            let page = rpc(
                &db,
                &teacher,
                "delivery_sessions",
                &[
                    q("own"),
                    "null".to_owned(),
                    "null".to_owned(),
                    "2".to_owned(),
                ],
                "aal1",
            )
            .await?;
            let page_items = page["items"].as_array().expect("items array");
            assert_eq!(page_items.len(), 2);
            assert_eq!(page["has_more"], true);
            let last = page_items.last().expect("last page item");
            let next = rpc(
                &db,
                &teacher,
                "delivery_sessions",
                &[
                    q("own"),
                    q(last["scheduled_start"].as_str().expect("scheduled_start")),
                    q(last["session_id"].as_str().expect("session_id")),
                    "2".to_owned(),
                ],
                "aal1",
            )
            .await?;
            let next_items = next["items"].as_array().expect("next items array");
            assert!(!next_items.iter().any(|r| {
                page_items
                    .iter()
                    .any(|p| p["session_id"] == r["session_id"])
            }));
            assert_err_matches(
                rpc(
                    &db,
                    &teacher,
                    "delivery_sessions",
                    &[q("own"), q(&a.start), "null".to_owned(), "2".to_owned()],
                    "aal1",
                )
                .await,
                "22023",
            );
            checks += 1;
            println!("PASS Concurrent archive draft edits, stale writes and pagination are deterministic");
        }

        // Check 10
        {
            save_draft(&db, &future, draft_payload(&future, json!({})), 0, &teacher).await?;
            assert_err_matches(
                submit_delivery(&db, &future, 1, &random_uuid(), &teacher).await,
                "22023",
            );
            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where user_id={}",
                q(&client)
            ))
            .await?;
            assert_eq!(
                list_sessions(&db, &client, "customer", "aal1").await?["items"]
                    .as_array()
                    .expect("items array")
                    .len(),
                0
            );
            assert_err_matches(
                rpc(&db, &client, "delivery_history", &[q(&a.session)], "aal1").await,
                "42501",
            );
            db.sql(&format!(
                "update public.profiles set active=false where id={}",
                q(&teacher)
            ))
            .await?;
            assert_err_matches(list_sessions(&db, &teacher, "own", "aal1").await, "42501");
            assert_err_matches(
                rpc(&db, &teacher, "delivery_history", &[q(&a.session)], "aal1").await,
                "42501",
            );
            db.sql(&format!(
                "update public.profiles set active=true where id={}",
                q(&teacher)
            ))
            .await?;
            checks += 1;
            println!("PASS Future evidence cannot be submitted; suspended actors and revoked memberships fail");
        }

        // Check 11
        {
            db.sql(&format!(
                "update public.job_claims set status='cancelled' where id={};update public.assignment_sessions set released_at=now() where claim_id={}",
                q(&b.claim),
                q(&b.claim),
            ))
            .await?;
            let sessions = list_sessions(&db, &teacher, "own", "aal1").await?;
            let item = sessions["items"]
                .as_array()
                .expect("items array")
                .iter()
                .find(|r| r["session_id"].as_str() == Some(&b.session))
                .expect("b session present")
                .clone();
            assert_eq!(item["can_edit"], false);
            assert_eq!(
                rpc(&db, &teacher, "delivery_history", &[q(&b.session)], "aal1").await?
                    ["submissions"]
                    .as_array()
                    .expect("submissions array")
                    .len(),
                2
            );
            assert_err_matches(
                save_draft(&db, &b, draft_payload(&b, json!({})), 5, &teacher).await,
                "42501",
            );
            let reopened = review_delivery(
                &db,
                &b,
                5,
                "request_correction",
                "Verify actual times on released assignment",
                &admin,
                "aal1",
            )
            .await?;
            assert_eq!(reopened["status"], "correction_requested");
            assert_eq!(
                rpc(&db, &teacher, "delivery_session", &[q(&b.session)], "aal1").await?
                    ["can_edit"],
                true
            );
            assert_err_matches(
                save_draft(&db, &b, draft_payload(&b, json!({})), 6, &teacher).await,
                "22023",
            );
            let actual_end_45m = format_utc_millis(b.start_ms + 45 * 60_000)?;
            save_draft(
                &db,
                &b,
                draft_payload(
                    &b,
                    json!({
                        "correction_reason": "Verified missing teaching minutes",
                        "actual_end": actual_end_45m,
                    }),
                ),
                6,
                &teacher,
            )
            .await?;
            let corrected = submit_delivery(&db, &b, 7, &random_uuid(), &teacher).await?;
            review_delivery(
                &db,
                &b,
                8,
                "confirm",
                "Reviewed fictional evidence",
                &admin,
                "aal1",
            )
            .await?;
            let history = rpc(&db, &teacher, "delivery_history", &[q(&b.session)], "aal1").await?;
            let submissions = history["submissions"].as_array().expect("submissions array");
            assert_eq!(submissions.len(), 3);
            assert_eq!(submissions[0]["id"], corrected["submission"]["id"]);
            assert_eq!(submissions[0]["scheduled_start"], item["scheduled_start"]);
            assert_eq!(submissions[0]["scheduled_end"], item["scheduled_end"]);
            assert_eq!(
                submissions[0]["correction_reason"],
                "Verified missing teaching minutes"
            );
            let unreported = create_assignment(&db, &mut day, &teacher, &org, false, false).await?;
            db.sql(&format!(
                "update public.assignment_sessions set released_at=now() where id={}",
                q(&unreported.session)
            ))
            .await?;
            assert_err_matches(
                save_draft(
                    &db,
                    &unreported,
                    draft_payload(&unreported, json!({})),
                    0,
                    &teacher,
                )
                .await,
                "42501",
            );
            checks += 1;
            println!("PASS Cancelled/released assignments retain own history and refuse new submissions");
        }

        // Check 12
        {
            let c = db
                .sql_json(&format!(
                    "select to_jsonb(c) from public.job_claims c where id={}",
                    q(&a.claim)
                ))
                .await?;
            assert_eq!(c["currency"], "AUD");
            assert_eq!(c["total_amount"].as_f64(), Some(100.0));
            assert_eq!(c["terms"], "Immutable fictional deal");
            assert_eq!(c["terms_version"], 1);
            assert_eq!(
                db.sql(&format!(
                    "select to_jsonb(i)::text from public.invoices i where id={}",
                    q(&invoice)
                ))
                .await?,
                invoice_before
            );
            assert_err_matches(
                rpc(
                    &db,
                    &teacher,
                    "delivery_history",
                    &[q(&foreign.session)],
                    "aal1",
                )
                .await,
                "42501",
            );
            let managed = list_sessions(&db, &admin, "management", "aal1").await?;
            assert!(
                managed["items"]
                    .as_array()
                    .expect("items array")
                    .iter()
                    .any(|r| r["session_id"].as_str() == Some(&foreign.session))
            );
            assert!(!managed.to_string().contains("Immutable fictional deal"));
            checks += 1;
            println!("PASS Delivery never changes accepted money, currency, terms or arbitrary claim access");
        }

        println!("PASS {checks} real delivery PostgreSQL groups");
        Ok(())
    })
    .await
    .expect("db_delivery failed");
}
