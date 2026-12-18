//! Ported from `scripts/assignment-amendments-db-tests.mjs`.
//! Exercises consent, immutable snapshots and invoice composition against the
//! former amendment creation routes and retention on the current database,
//! plus exact retirement and honest approval history on the current schema.

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{random_uuid, read_migration_text};
use jiff::Timestamp;
use serde_json::{Value, json};

fn parse_ts_ms(raw: &str) -> Result<i64, QaError> {
    raw.parse::<Timestamp>()
        .map(|ts| ts.as_millisecond())
        .map_err(|e| QaError::new(format!("invalid timestamp {raw:?}: {e}")))
}

fn format_rpc_args(parameters: &[Value]) -> Result<String, QaError> {
    let mut parts = Vec::with_capacity(parameters.len());
    for value in parameters {
        let part = match value {
            Value::Null => "null".to_owned(),
            Value::Array(items) => {
                let joined = items
                    .iter()
                    .map(|item| {
                        item.as_str()
                            .ok_or_else(|| QaError::new("expected string array element"))
                    })
                    .collect::<Result<Vec<_>, _>>()?
                    .join(",");
                q(&format!("{{{joined}}}"))
            }
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::String(s) => q(s),
            Value::Object(_) => q(&serde_json::to_string(value)?),
        };
        parts.push(part);
    }
    Ok(parts.join(","))
}

async fn rpc_json(
    db: &TestDatabase,
    who: &str,
    name: &str,
    parameters: &[Value],
    rows: bool,
) -> Result<Value, QaError> {
    let args = format_rpc_args(parameters)?;
    let call = format!("public.{name}({args})");
    let query = if rows {
        format!("select coalesce(jsonb_agg(result),'[]'::jsonb) from {call} result")
    } else {
        format!("select to_jsonb({call})")
    };
    db.actor_json(who, &query).await
}

async fn rpc_text_json(
    db: &TestDatabase,
    who: &str,
    name: &str,
    parameters: &[Value],
) -> Result<Value, QaError> {
    let args = parameters
        .iter()
        .map(|value| match value {
            Value::Null => Ok("null".to_owned()),
            Value::Number(n) => Ok(n.to_string()),
            Value::String(s) => Ok(q(s)),
            _ => Ok(q(&serde_json::to_string(value)?)),
        })
        .collect::<Result<Vec<_>, QaError>>()?
        .join(",");
    let raw = db
        .actor(
            who,
            &format!("select to_jsonb(public.{name}({args}))::text"),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

#[tokio::test]
async fn db_consented_assignment_amendments() {
    if !qa::require_portal_test_mode("db_consented_assignment_amendments") {
        return;
    }

    with_test_database(
        "consented_assignment_amendments",
        TestDatabaseOptions::migrations_through("20261207084557"),
        |db| async move {
            let admin = random_uuid();
            let lecturer = random_uuid();
            let other = random_uuid();
            let client = random_uuid();
            let other_client = random_uuid();
            let organisation = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let course_session = random_uuid();
            let another_course_session = random_uuid();
            let topic = random_uuid();

            let actors = [
                (&admin, "admin"),
                (&lecturer, "lecturer"),
                (&other, "lecturer"),
                (&client, "client"),
                (&other_client, "client"),
            ];
            let users_sql = actors
                .iter()
                .enumerate()
                .map(|(index, (id, role))| {
                    format!(
                        "({},{},now())",
                        q(id),
                        q(&format!("{role}{index}@example.invalid"))
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let roles_sql = actors
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "
        insert into auth.users(id,email,email_confirmed_at)
        values {users_sql};
        insert into public.user_roles(user_id,role)
        values {roles_sql};
        insert into public.organisations(id,name) values({},'Fictional academy');
        insert into public.client_organisation_memberships(organisation_id,user_id)
          values({},{}),({},{});
        insert into public.course_templates(id,title,description)
          values({},'Fictional workshop','Fictional workshop description');
        insert into public.course_runs(id,template_id,organisation_id) values({},{},{});
        insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
          values({},{},now()+interval '10 days',now()+interval '10 days 1 hour'),
                ({},{},now()+interval '11 days',now()+interval '11 days 1 hour');
        insert into public.topics(id,label_de,label_en,kind)
          values({},'Fiktives Thema','Fictional topic','topic');
        insert into public.lecturer_topics(user_id,topic_id,verified)
          values({},{},false);
    ",
                q(&organisation),
                q(&organisation),
                q(&client),
                q(&organisation),
                q(&other_client),
                q(&template),
                q(&run),
                q(&template),
                q(&organisation),
                q(&course_session),
                q(&run),
                q(&another_course_session),
                q(&run),
                q(&topic),
                q(&lecturer),
                q(&topic),
            ))
            .await?;

            // Read or mutate exclusively using the public authenticated contracts.
            takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;

            let offer = |linked: bool| {
                let db = db.clone();
                let run = run.clone();
                let admin = admin.clone();
                let lecturer = lecturer.clone();
                let topic = topic.clone();
                async move {
                    let job = random_uuid();
                    let sessions_sql = if linked {
                        format!(
                            "insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
                   select {},id,starts_at,ends_at from public.course_sessions where course_run_id={}",
                            q(&job),
                            q(&run)
                        )
                    } else {
                        format!(
                            "insert into public.job_sessions(job_id,starts_at,ends_at)
                   values({},now()+interval '5 days',now()+interval '5 days 1 hour')",
                            q(&job)
                        )
                    };
                    db.sql(&format!(
                        "
            insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,
              amount,total_amount,currency,rate_unit,terms,created_by)
            values({},{},'Fictional teaching block',
              'Fictional academy','onsite','published',100,100,'AUD','fixed_total',
              'Original accepted terms',{});
            {sessions_sql};
            insert into public.job_requirements(job_id,topic_id) values({},{});
        ",
                        q(&job),
                        if linked { q(&run) } else { "null".to_owned() },
                        q(&admin),
                        q(&job),
                        q(&topic),
                    ))
                    .await?;
                    if linked {
                        // Capture a real role-based quote and accepted revenue row for the company.
                        db.actor(
                            &admin,
                            &format!("select public.set_job_commission({},300,300,null)", q(&job)),
                        )
                        .await?;
                    }
                    let terms_query = if linked {
                        format!(
                            "select private.role_quote_version(terms_version,{}) from public.jobs where id={}",
                            q(&lecturer),
                            q(&job)
                        )
                    } else {
                        format!("select terms_version from public.jobs where id={}", q(&job))
                    };
                    let terms_version: i64 = db
                        .sql(&terms_query)
                        .await?
                        .parse()
                        .map_err(|e: std::num::ParseIntError| QaError::new(e.to_string()))?;
                    let claim = rpc_json(
                        &db,
                        &lecturer,
                        "claim_job",
                        &[json!(job), json!(random_uuid()), json!(terms_version)],
                        false,
                    )
                    .await?;
                    assert_eq!(claim["status"], "confirmed");
                    let claim_id = claim["claim_id"]
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| QaError::new("missing claim_id"))?;
                    Ok::<(String, String), QaError>((job, claim_id))
                }
            };

            let standalone = offer(false).await?;
            let linked = offer(true).await?;

            let draft = |who: &str, claim: &str, changes: Value, key: Option<String>| {
                let db = db.clone();
                let who = who.to_owned();
                let claim = claim.to_owned();
                let req_key = key.unwrap_or_else(random_uuid);
                async move {
                    rpc_json(
                        &db,
                        &who,
                        "save_assignment_change",
                        &[
                            Value::Null,
                            json!(claim),
                            json!({ "reason": "Fictional change reason", "changes": changes }),
                            json!(0),
                            json!(req_key),
                        ],
                        false,
                    )
                    .await
                }
            };
            let current = |id: &str, who: &str| {
                let db = db.clone();
                let id = id.to_owned();
                let who = who.to_owned();
                async move {
                    let list = rpc_json(&db, &who, "assignment_changes", &[json!(id)], false).await?;
                    list.as_array()
                        .and_then(|arr| arr.first())
                        .cloned()
                        .ok_or_else(|| QaError::new("expected assignment_changes[0]"))
                }
            };
            let advance = |id: &str,
                           action_name: &str,
                           who: &str,
                           key: Option<String>,
                           version: Option<i64>,
                           note: &str| {
                let db = db.clone();
                let id = id.to_owned();
                let action_name = action_name.to_owned();
                let who = who.to_owned();
                let req_key = key.unwrap_or_else(random_uuid);
                let note = note.to_owned();
                let admin = admin.clone();
                async move {
                    let ver = match version {
                        Some(v) => v,
                        None => current(&id, &admin).await?["version"]
                            .as_i64()
                            .ok_or_else(|| QaError::new("missing version"))?,
                    };
                    rpc_json(
                        &db,
                        &who,
                        "assignment_change_action",
                        &[json!(id), json!(action_name), json!(ver), json!(note), json!(req_key)],
                        false,
                    )
                    .await
                }
            };

            let next_ms = now_ms() + 7 * 86_400_000;
            let next = format_utc_millis(next_ms)?;
            let next_end = format_utc_millis(next_ms + 3_600_000)?;
            let long_terms = "Jointly accepted revised terms ".repeat(300);
            let changes = json!({
                "location": "Fictional venue",
                "terms": long_terms.trim(),
                "amount": 125,
                "total_amount": 125,
                "sessions": [{ "starts_at": next, "ends_at": next_end }],
            });
            let original = db
                .sql(&format!(
                    "select to_jsonb(c) from public.job_claims c where id={}",
                    q(&standalone.1)
                ))
                .await?;
            let key = random_uuid();
            let amendment_val = draft(&admin, &standalone.1, changes.clone(), Some(key.clone())).await?;
            let amendment = amendment_val
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("expected amendment id string"))?;
            assert_eq!(
                draft(&admin, &standalone.1, changes.clone(), Some(key.clone())).await?,
                amendment_val
            );
            let mut bad_changes = changes.clone();
            bad_changes["amount"] = json!(126);
            let err = draft(&admin, &standalone.1, bad_changes, Some(key))
                .await
                .expect_err("expected retry conflict");
            assert!(err.matches("retry conflict"), "{err}");
            let err = current(&amendment, &other)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            advance(&amendment, "submit", &admin, None, None, "").await?;
            advance(&amendment, "accept", &admin, None, None, "").await?;
            let err = advance(&amendment, "apply", &admin, None, None, "")
                .await
                .expect_err("expected independent acceptance error");
            assert!(
                err.matches("Independent management and lecturer acceptance"),
                "{err}"
            );
            advance(&amendment, "accept", &lecturer, None, None, "").await?;
            let proof_key = random_uuid();
            let proof_version = current(&amendment, &admin).await?["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("missing proof_version"))?;
            assert_eq!(
                advance(
                    &amendment,
                    "apply",
                    &admin,
                    Some(proof_key.clone()),
                    Some(proof_version),
                    "",
                )
                .await?,
                amendment_val
            );
            assert_eq!(
                advance(
                    &amendment,
                    "apply",
                    &admin,
                    Some(proof_key),
                    Some(proof_version),
                    "",
                )
                .await?,
                amendment_val
            );
            assert_eq!(current(&amendment, &admin).await?["status"], "applied");
            assert_eq!(
                db.sql(&format!(
                    "select to_jsonb(c) from public.job_claims c where id={}",
                    q(&standalone.1)
                ))
                .await?,
                original
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.assignment_session_supersessions x
        join public.assignment_sessions s on s.id=x.session_id where s.claim_id={} and s.released_at is not null",
                    q(&standalone.1)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={} and released_at is null and starts_at={}",
                    q(&standalone.1),
                    q(&next)
                ))
                .await?,
                "1"
            );
            println!(
                "PASS independent consent, exact idempotency, archived sessions and original claim preservation"
            );

            let earnings_list = rpc_json(&db, &lecturer, "finance_earnings", &[json!(false)], true).await?;
            let earnings = earnings_list
                .as_array()
                .ok_or_else(|| QaError::new("expected finance_earnings array"))?
                .iter()
                .find(|entry| entry["claim_id"].as_str() == Some(standalone.1.as_str()))
                .ok_or_else(|| QaError::new("missing earnings entry for standalone claim"))?;
            assert_eq!(earnings["total_amount"].as_f64(), Some(125.0));
            assert_eq!(earnings["currency"], "AUD");
            assert_eq!(earnings["invoice_review_required"], json!(false));
            assert_eq!(
                parse_ts_ms(
                    earnings["invoice_eligible_at"]
                        .as_str()
                        .ok_or_else(|| QaError::new("missing invoice_eligible_at"))?
                )?,
                parse_ts_ms(&next_end)?
            );
            let document = random_uuid();
            let version = random_uuid();
            let client_id = random_uuid();
            let invoice_key = random_uuid();
            db.sql(&format!(
                "
        insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
          values({},{},{},'personal','invoice','Fictional invoice.pdf','application/pdf',100,'clean',{});
        insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
          values({},{},{},{},1,'fixture/invoice.pdf','Fictional invoice.pdf','application/pdf',100,repeat('a',64),'clean');
        update public.documents set current_version_id={} where id={};
    ",
                q(&document),
                q(&lecturer),
                q(&lecturer),
                q(&client_id),
                q(&version),
                q(&document),
                q(&lecturer),
                q(&client_id),
                q(&version),
                q(&document),
            ))
            .await?;
            let issued = format_utc_millis(now_ms())?[..10].to_owned();
            let input = vec![
                json!("AMEND-1"),
                json!([standalone.1.clone()]),
                json!(version),
                json!(issued),
                Value::Null,
                json!(invoice_key),
            ];
            let err = rpc_json(&db, &lecturer, "submit_invoice", &input, false)
                .await
                .expect_err("expected invoice_not_ready");
            assert!(err.matches("invoice_not_ready"), "{err}");
            // Advance only the current scheduled fixture, leaving actual superseded evidence in the future.
            db.sql(&format!(
                "
        update public.assignment_sessions set starts_at=now()-interval '2 hours',ends_at=now()-interval '1 hour'
          where claim_id={} and released_at is null;
        update public.job_sessions set starts_at=now()-interval '2 hours',ends_at=now()-interval '1 hour'
          where job_id={};
    ",
                q(&standalone.1),
                q(&standalone.0),
            ))
            .await?;
            let invoice_val = rpc_json(&db, &lecturer, "submit_invoice", &input, false).await?;
            let invoice = invoice_val
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("expected invoice id string"))?;
            assert_eq!(
                rpc_json(&db, &lecturer, "submit_invoice", &input, false).await?,
                invoice_val
            );
            assert_eq!(
                db.sql(&format!(
                    "select i.total_amount||'|'||i.currency||'|'||(i.due_on-i.issued_on)||'|'||(a.change_id={})
        from public.invoices i join public.invoice_items item on item.invoice_id=i.id
        join private.assignment_amendments a on a.id=item.amendment_id where i.id={}",
                    q(&amendment),
                    q(&invoice),
                ))
                .await?,
                "125.00|AUD|30|true"
            );
            println!(
                "PASS current schedule invoice eligibility, immutable amendment link, original currency and due-date default"
            );

            // A company can propose an operational change in its own course. Sibling
            // contacts never receive that request, and term/fee changes remain private.
            let err = draft(&client, &linked.1, json!({ "amount": 1 }), None)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = draft(
                &client,
                &linked.1,
                json!({ "sessions": changes["sessions"] }),
                None,
            )
            .await
            .expect_err("expected session count error");
            assert!(err.matches("must keep its session count"), "{err}");

            let linked_rows = || {
                let db = db.clone();
                let job = linked.0.clone();
                async move {
                    db.sql_json(&format!(
                        "
      select jsonb_agg(jsonb_build_object('offer',j.id,'course',s.id,
          'starts_at',s.starts_at,'ends_at',s.ends_at,'matched',s.starts_at=j.starts_at and s.ends_at=j.ends_at)
        order by j.starts_at)
      from public.job_sessions j join public.course_sessions s on s.id=j.course_session_id
      where j.job_id={}
    ",
                        q(&job)
                    ))
                    .await
                }
            };
            let originals = linked_rows().await?;
            let move_by_day = |row: &Value| -> Result<Value, QaError> {
                let s = parse_ts_ms(
                    row["starts_at"]
                        .as_str()
                        .ok_or_else(|| QaError::new("missing starts_at"))?,
                )? + 86_400_000;
                let e = parse_ts_ms(
                    row["ends_at"]
                        .as_str()
                        .ok_or_else(|| QaError::new("missing ends_at"))?,
                )? + 86_400_000;
                Ok(json!({
                    "starts_at": format_utc_millis(s)?,
                    "ends_at": format_utc_millis(e)?,
                }))
            };
            // The first destination is the old second slot. Both existing IDs must
            // survive and the immediate job-session exclusion must still be enforced.
            let moved: Vec<Value> = originals
                .as_array()
                .ok_or_else(|| QaError::new("expected originals array"))?
                .iter()
                .map(move_by_day)
                .collect::<Result<Vec<_>, _>>()?;
            let company_change_val = draft(
                &client,
                &linked.1,
                json!({
                    "location": "Fictional company venue",
                    "sessions": moved,
                }),
                None,
            )
            .await?;
            let company_change = company_change_val
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("expected company_change id"))?;
            assert_eq!(
                current(&company_change, &client).await?["schedule_editable"],
                json!(true)
            );
            assert_eq!(
                current(&company_change, &client).await?["original"]["amount"],
                Value::Null
            );
            assert_eq!(
                current(&company_change, &client).await?["original"]["terms"],
                Value::Null
            );
            let err = current(&company_change, &other_client)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            advance(&company_change, "submit", &client, None, None, "").await?;
            let err = advance(&company_change, "accept", &client, None, None, "")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let hidden = current(&company_change, &lecturer).await?;
            assert_eq!(hidden["awaits_location_disclosure"], json!(true));
            assert_eq!(hidden["proposed"]["location_hidden"], json!(true));
            assert_eq!(hidden["proposed"]["location"], "");
            let err = advance(&company_change, "accept", &lecturer, None, None, "")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            db.actor(
                &admin,
                "select public.save_assignment_customer_settings('on_confirmation',168,0)",
            )
            .await?;
            assert_eq!(
                current(&company_change, &lecturer).await?["proposed"]["location"],
                "Fictional company venue"
            );
            advance(&company_change, "accept", &lecturer, None, None, "").await?;
            advance(&company_change, "accept", &admin, None, None, "").await?;
            advance(&company_change, "apply", &admin, None, None, "").await?;
            assert_eq!(
                db.sql(&format!("select venue from public.course_runs where id={}", q(&run)))
                    .await?,
                "Fictional company venue"
            );
            let rescheduled = linked_rows().await?;
            let orig_ids: Vec<(&str, &str)> = originals
                .as_array()
                .ok_or_else(|| QaError::new("expected originals array"))?
                .iter()
                .map(|r| {
                    (
                        r["offer"].as_str().unwrap_or(""),
                        r["course"].as_str().unwrap_or(""),
                    )
                })
                .collect();
            let resched_ids: Vec<(&str, &str)> = rescheduled
                .as_array()
                .ok_or_else(|| QaError::new("expected rescheduled array"))?
                .iter()
                .map(|r| {
                    (
                        r["offer"].as_str().unwrap_or(""),
                        r["course"].as_str().unwrap_or(""),
                    )
                })
                .collect();
            assert_eq!(resched_ids, orig_ids);
            let resched_times: Vec<(i64, i64, bool)> = rescheduled
                .as_array()
                .ok_or_else(|| QaError::new("expected rescheduled array"))?
                .iter()
                .map(|row| {
                    Ok((
                        parse_ts_ms(row["starts_at"].as_str().unwrap_or(""))?,
                        parse_ts_ms(row["ends_at"].as_str().unwrap_or(""))?,
                        row["matched"].as_bool().unwrap_or(false),
                    ))
                })
                .collect::<Result<Vec<_>, QaError>>()?;
            let moved_times: Vec<(i64, i64, bool)> = moved
                .iter()
                .map(|row| {
                    Ok((
                        parse_ts_ms(row["starts_at"].as_str().unwrap_or(""))?,
                        parse_ts_ms(row["ends_at"].as_str().unwrap_or(""))?,
                        true,
                    ))
                })
                .collect::<Result<Vec<_>, QaError>>()?;
            assert_eq!(resched_times, moved_times);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions s
      join private.assignment_session_supersessions x on x.session_id=s.id
      where s.claim_id={} and s.released_at is not null",
                    q(&linked.1)
                ))
                .await?,
                "2"
            );
            println!(
                "PASS company-scoped same-count rescheduling preserves course and job identities through a slot collision"
            );

            let delayed_sessions: Vec<Value> = rescheduled
                .as_array()
                .ok_or_else(|| QaError::new("expected rescheduled array"))?
                .iter()
                .map(move_by_day)
                .collect::<Result<Vec<_>, _>>()?;
            let delayed = draft(
                &admin,
                &linked.1,
                json!({ "sessions": delayed_sessions }),
                None,
            )
            .await?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| QaError::new("expected delayed id"))?;
            advance(&delayed, "submit", &admin, None, None, "").await?;
            advance(&delayed, "accept", &admin, None, None, "").await?;
            advance(&delayed, "accept", &lecturer, None, None, "").await?;
            db.sql(&format!(
                "insert into private.course_attendance_audit(session_id,user_id,actor_id,new_state,reason)
      values({},{},{},'{{\"state\":\"absent\"}}','Fictional retained correction')",
                q(&course_session),
                q(&other),
                q(&admin),
            ))
            .await?;
            let err = advance(&delayed, "apply", &admin, None, None, "")
                .await
                .expect_err("expected dependent records error");
            assert!(err.matches("dependent records or another owner"), "{err}");
            assert_eq!(
                current(&delayed, &admin).await?["schedule_editable"],
                json!(false)
            );
            assert_eq!(linked_rows().await?, rescheduled);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_attendance_audit where session_id={}",
                    q(&course_session)
                ))
                .await?,
                "1"
            );
            println!(
                "PASS evidence arriving after consent blocks the schedule move and retains its original record"
            );

            let revenue_before = db
                .sql(&format!(
                    "select to_jsonb(r) from private.claim_revenue_ledger r where claim_id={}",
                    q(&linked.1)
                ))
                .await?;
            let excessive = draft(
                &lecturer,
                &linked.1,
                json!({ "amount": 301, "total_amount": 301 }),
                None,
            )
            .await?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| QaError::new("expected excessive id"))?;
            advance(&excessive, "submit", &lecturer, None, None, "").await?;
            advance(&excessive, "accept", &lecturer, None, None, "").await?;
            let err = advance(&excessive, "accept", &admin, None, None, "")
                .await
                .expect_err("expected exceeds customer charge error");
            assert!(
                err.matches("exceeds the unchanged customer charge"),
                "{err}"
            );
            let margin = draft(
                &lecturer,
                &linked.1,
                json!({ "amount": 170, "total_amount": 170 }),
                None,
            )
            .await?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| QaError::new("expected margin id"))?;
            advance(&margin, "submit", &lecturer, None, None, "").await?;
            advance(&margin, "accept", &lecturer, None, None, "").await?;
            advance(&margin, "accept", &admin, None, None, "").await?;
            advance(&margin, "apply", &admin, None, None, "").await?;
            assert_eq!(
                db.sql(&format!(
                    "select to_jsonb(r) from private.claim_revenue_ledger r where claim_id={}",
                    q(&linked.1)
                ))
                .await?,
                revenue_before
            );
            assert_eq!(
                db.sql(&format!(
                    "select total_amount from public.jobs where id={}",
                    q(&linked.0)
                ))
                .await?,
                "0.00"
            );
            let reports = rpc_json(
                &db,
                &admin,
                "commission_report",
                &[json!(organisation)],
                true,
            )
            .await?;
            let report = reports
                .as_array()
                .and_then(|arr| arr.first())
                .ok_or_else(|| QaError::new("expected commission_report[0]"))?;
            assert_eq!(report["gross_total_amount"].as_f64(), Some(300.0));
            assert_eq!(report["lecturer_net_total_amount"].as_f64(), Some(170.0));
            assert_eq!(report["platform_total_amount"].as_f64(), Some(130.0));
            let forecast_window = db
                .sql(&format!(
                    "
        select min(session.starts_at at time zone (
          select time_zone from public.profiles where id={}
        ))::date::text || '|' ||
        (min(session.starts_at at time zone (
          select time_zone from public.profiles where id={}
        ))::date + 1)::text
        from public.assignment_sessions session
        where session.claim_id={} and session.released_at is null
      ",
                    q(&admin),
                    q(&admin),
                    q(&linked.1),
                ))
                .await?;
            let (forecast_from, forecast_until) = forecast_window
                .split_once('|')
                .ok_or_else(|| QaError::new("expected forecast window separator"))?;
            let forecast = rpc_json(
                &db,
                &admin,
                "finance_forecast",
                &[json!(forecast_from), json!(forecast_until), json!(0)],
                false,
            )
            .await?;
            let month = forecast["months"]
                .as_array()
                .and_then(|arr| arr.first())
                .ok_or_else(|| QaError::new("expected forecast.months[0]"))?;
            assert_eq!(month["accepted_lecturer_cost"].as_f64(), Some(170.0));
            assert_eq!(month["accepted_gross_known"].as_f64(), Some(300.0));
            assert_eq!(month["accepted_margin_known"].as_f64(), Some(130.0));
            db.sql(read_migration_text(
                "20261207101200_single_lecturer_assignment.sql",
            )?)
            .await?;
            let retained_forecast = rpc_json(
                &db,
                &admin,
                "finance_forecast",
                &[json!(forecast_from), json!(forecast_until), json!(0)],
                false,
            )
            .await?;
            assert_eq!(retained_forecast["months"], forecast["months"]);
            println!(
                "PASS commissioned amendments preserve gross and raw prices and still feed forecasts after migration"
            );
            Ok(())
        },
    )
    .await
    .expect("db_consented_assignment_amendments failed");
}

#[tokio::test]
async fn db_linked_assignment_retirement() {
    if !qa::require_portal_test_mode("db_linked_assignment_retirement") {
        return;
    }

    with_default_test_database("linked_assignment_retirement", |db| async move {
        let admin = random_uuid();
        let lecturer = random_uuid();
        let outsider = random_uuid();
        let organisation = random_uuid();
        let template = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
    ({},'retirement-admin@example.invalid',now()),
    ({},'retirement-lecturer@example.invalid',now()),
    ({},'retirement-outsider@example.invalid',now());
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'lecturer'),({},'lecturer');
    insert into public.organisations(id,name) values ({},'Fictional retirement company');
    insert into public.course_templates(id,title,owner_organisation_id)
      values ({},'Fictional linked course',{});",
            q(&admin),
            q(&lecturer),
            q(&outsider),
            q(&admin),
            q(&lecturer),
            q(&outsider),
            q(&organisation),
            q(&template),
            q(&organisation),
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;

        let inspect = |id: &str, who: &str| {
            let db = db.clone();
            let id = id.to_owned();
            let who = who.to_owned();
            async move {
                let list = rpc_text_json(&db, &who, "assignment_changes", &[json!(id)]).await?;
                list.as_array()
                    .and_then(|arr| arr.first())
                    .cloned()
                    .ok_or_else(|| QaError::new("expected assignment_changes[0]"))
            }
        };
        let save = |who: &str, claim: &str, changes: Value| {
            let db = db.clone();
            let who = who.to_owned();
            let claim = claim.to_owned();
            async move {
                rpc_text_json(
                    &db,
                    &who,
                    "save_assignment_change",
                    &[
                        Value::Null,
                        json!(claim),
                        json!({
                            "reason": "One fictional appointment was entered by mistake.",
                            "changes": changes,
                        }),
                        json!(0),
                        json!(random_uuid()),
                    ],
                )
                .await
            }
        };
        let action = |who: &str, id: &str, action_type: &str, version: i64, request: Option<String>| {
            let db = db.clone();
            let who = who.to_owned();
            let id = id.to_owned();
            let action_type = action_type.to_owned();
            let req = request.unwrap_or_else(random_uuid);
            async move {
                rpc_text_json(
                    &db,
                    &who,
                    "assignment_change_action",
                    &[
                        json!(id),
                        json!(action_type),
                        json!(version),
                        json!("Fictional correction justification."),
                        json!(req),
                    ],
                )
                .await
            }
        };
        let original_slots = |claim: &str| {
            let db = db.clone();
            let claim = claim.to_owned();
            async move {
                db.sql_json(&format!(
                    "select coalesce(jsonb_agg(to_jsonb(slot) order by slot.starts_at),'[]')
    from public.assignment_sessions slot where claim_id={} and released_at is null",
                    q(&claim)
                ))
                .await
            }
        };
        let live_schedule = |job: &str| {
            let db = db.clone();
            let job = job.to_owned();
            async move {
                db.sql_json(&format!(
                    "select jsonb_agg(jsonb_build_object('offer',offer.id,'course',slot.id,
    'starts_at',slot.starts_at,'ends_at',slot.ends_at) order by slot.starts_at)
    from public.job_sessions offer join public.course_sessions slot on slot.id=offer.course_session_id
    where offer.job_id={} and (offer.starts_at,offer.ends_at)=(slot.starts_at,slot.ends_at)",
                    q(&job)
                ))
                .await
            }
        };

        struct SeededAssignment {
            job: String,
            first: String,
            claim: String,
        }

        let seed = |index: i64, unit: &str, rate: f64, total: f64, linked: bool| {
            let db = db.clone();
            let template = template.clone();
            let organisation = organisation.clone();
            let admin = admin.clone();
            let lecturer = lecturer.clone();
            let unit = unit.to_owned();
            async move {
                let run = random_uuid();
                let job = random_uuid();
                let first = random_uuid();
                let second = random_uuid();
                let year: i32 = format_utc_millis(now_ms())?[..4]
                    .parse()
                    .map_err(|e: std::num::ParseIntError| QaError::new(e.to_string()))?;
                let jan1_07 = format!("{:04}-01-01T07:00:00Z", year + 2)
                    .parse::<Timestamp>()
                    .map_err(|e| QaError::new(e.to_string()))?
                    .as_millisecond();
                let start_ms = jan1_07 + (2 + 3 * index) * 86_400_000;
                let first_end_ms = start_ms + 90 * 60_000;
                let next_ms = start_ms + 86_400_000;
                let next_end_ms = next_ms + 45 * 60_000;
                let start_iso = format_utc_millis(start_ms)?;
                let first_end_iso = format_utc_millis(first_end_ms)?;
                let next_iso = format_utc_millis(next_ms)?;
                let next_end_iso = format_utc_millis(next_end_ms)?;
                let course_sql = if linked {
                    format!(
                        "insert into public.course_runs(id,template_id,organisation_id)
      values ({},{},{});
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
        ({},{},{},{}),
        ({},{},{},{});",
                        q(&run),
                        q(&template),
                        q(&organisation),
                        q(&first),
                        q(&run),
                        q(&start_iso),
                        q(&first_end_iso),
                        q(&second),
                        q(&run),
                        q(&next_iso),
                        q(&next_end_iso),
                    )
                } else {
                    String::new()
                };
                let job_sessions_sql = if linked {
                    format!(
                        "insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
        select {},id,starts_at,ends_at from public.course_sessions where course_run_id={};",
                        q(&job),
                        q(&run),
                    )
                } else {
                    format!(
                        "insert into public.job_sessions(job_id,starts_at,ends_at) values
        ({},{},{}),
        ({},{},{});",
                        q(&job),
                        q(&start_iso),
                        q(&first_end_iso),
                        q(&job),
                        q(&next_iso),
                        q(&next_end_iso),
                    )
                };
                db.sql(&format!(
                    "{course_sql}
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,
        amount,total_amount,currency,rate_unit,terms,created_by) values
        ({},{},'Fictional teaching block','Fictional company','onsite','published',
        {rate},{total},'EUR',{},'Original accepted terms',{});
      {job_sessions_sql}",
                    q(&job),
                    if linked { q(&run) } else { "null".to_owned() },
                    q(&unit),
                    q(&admin),
                ))
                .await?;
                let claim = rpc_text_json(
                    &db,
                    &lecturer,
                    "claim_job",
                    &[json!(job), json!(random_uuid()), json!(1)],
                )
                .await?;
                assert_eq!(claim["status"], "confirmed");
                let claim_id = claim["claim_id"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| QaError::new("missing claim_id"))?;
                Ok::<SeededAssignment, QaError>(SeededAssignment {
                    job,
                    first,
                    claim: claim_id,
                })
            }
        };

        for (index, unit, rate, total, expected) in [
            (0_i64, "fixed_total", 2000.0, 2000.0, 2000.0),
            (1, "per_day", 300.0, 600.0, 300.0),
            (2, "per_hour", 100.0, 225.0, 75.0),
            (3, "per_teaching_unit", 90.0, 270.0, 90.0),
            (4, "per_day", 250.0, 550.0, 300.0),
        ] {
            let source = seed(index, unit, rate, total, true).await?;
            let slots_val = original_slots(&source.claim).await?;
            let slots = slots_val
                .as_array()
                .ok_or_else(|| QaError::new("expected original slots array"))?;
            let removed = slots[0].clone();
            let retained = slots[1].clone();
            let removed_id = removed["id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing removed.id"))?;
            let retained_id = retained["id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing retained.id"))?
                .to_owned();
            let schedules_val = live_schedule(&source.job).await?;
            let schedules = schedules_val
                .as_array()
                .ok_or_else(|| QaError::new("expected schedules array"))?;
            let original_claim = db
                .sql(&format!(
                    "select to_jsonb(c) from public.job_claims c where id={}",
                    q(&source.claim)
                ))
                .await?;
            let candidates = rpc_text_json(&db, &admin, "changeable_assignments", &[]).await?;
            let admin_entry = candidates
                .as_array()
                .ok_or_else(|| QaError::new("expected changeable_assignments array"))?
                .iter()
                .find(|c| c["claim_id"].as_str() == Some(source.claim.as_str()))
                .ok_or_else(|| QaError::new("missing admin candidate"))?;
            let candidate_slot = admin_entry["retirement_candidates"]
                .as_array()
                .ok_or_else(|| QaError::new("expected retirement_candidates"))?
                .iter()
                .find(|r| r["session_id"].as_str() == Some(removed_id))
                .ok_or_else(|| QaError::new("missing retirement_candidate for removed"))?;
            assert_eq!(candidate_slot["proposed_total_amount"].as_f64(), Some(expected));

            let lecturer_candidates =
                rpc_text_json(&db, &lecturer, "changeable_assignments", &[]).await?;
            let lecturer_entry = lecturer_candidates
                .as_array()
                .ok_or_else(|| QaError::new("expected lecturer changeable_assignments array"))?
                .iter()
                .find(|c| c["claim_id"].as_str() == Some(source.claim.as_str()))
                .ok_or_else(|| QaError::new("missing lecturer candidate"))?;
            assert!(lecturer_entry.get("retirement_candidates").is_none());

            let err = save(&lecturer, &source.claim, json!({ "retire_session_id": removed_id }))
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = save(
                &admin,
                &source.claim,
                json!({ "retire_session_id": removed_id, "amount": 1 }),
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            let err = save(
                &admin,
                &source.claim,
                json!({ "retire_session_id": random_uuid() }),
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let id_val =
                save(&admin, &source.claim, json!({ "retire_session_id": removed_id })).await?;
            let id = id_val
                .as_str()
                .ok_or_else(|| QaError::new("expected amendment id"))?;
            let review = inspect(id, &admin).await?;
            assert_eq!(review["can_apply_direct_correction"], json!(true));
            assert_eq!(review["retired_session"]["session_id"], removed_id);
            assert_eq!(review["proposed"]["total_amount"].as_f64(), Some(expected));
            assert_eq!(
                inspect(id, &lecturer).await?["proposed"]["total_amount"].as_f64(),
                Some(expected)
            );
            assert_eq!(live_schedule(&source.job).await?, schedules_val);
            let review_ver = review["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("missing review.version"))?;
            let err = action(&outsider, id, "apply_direct_correction", review_ver, None)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = action(&admin, id, "apply_direct_correction", review_ver + 1, None)
                .await
                .expect_err("expected 40001|PT409");
            assert!(err.matches("40001") || err.matches("PT409"), "{err}");
            let retry_key = random_uuid();
            assert_eq!(
                action(
                    &admin,
                    id,
                    "apply_direct_correction",
                    review_ver,
                    Some(retry_key.clone()),
                )
                .await?,
                id_val
            );
            assert_eq!(
                action(
                    &admin,
                    id,
                    "apply_direct_correction",
                    review_ver,
                    Some(retry_key),
                )
                .await?,
                id_val
            );
            let applied = inspect(id, &admin).await?;
            assert_eq!(applied["status"], "applied");
            assert_eq!(applied["applied_as_correction"], json!(true));
            assert_eq!(applied["manager_approved"], json!(false));
            assert_eq!(applied["lecturer_approved"], json!(false));
            assert_eq!(
                live_schedule(&source.job).await?,
                Value::Array(vec![schedules[1].clone()])
            );
            assert_eq!(
                original_slots(&source.claim).await?,
                Value::Array(vec![retained])
            );
            assert_eq!(
                db.sql(&format!(
                    "select to_jsonb(c) from public.job_claims c where id={}",
                    q(&source.claim)
                ))
                .await?,
                original_claim
            );
            assert_eq!(
                db.sql(&format!(
                    "select (private.effective_assignment({})->>'total_amount')::numeric = {expected}",
                    q(&source.claim)
                ))
                .await?,
                "t"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.shared_course_retired_sessions r
      join private.assignment_amendments change on change.change_id=r.group_id
      join private.assignment_session_supersessions retained on retained.amendment_id=change.id
      where r.course_session_id={} and change.approval_mode='staff_correction' and retained.session_id={}",
                    q(&source.first),
                    q(removed_id)
                ))
                .await?,
                "1"
            );
            assert_eq!(db.sql("select count(*) from public.invoices").await?, "0");
            let err = save(
                &admin,
                &source.claim,
                json!({ "retire_session_id": retained_id }),
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
        }

        let guarded = seed(5, "fixed_total", 2000.0, 2000.0, true).await?;
        let guarded_slots = original_slots(&guarded.claim).await?;
        let removed_id = guarded_slots[0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing guarded removed.id"))?
            .to_owned();
        let id_val = save(
            &admin,
            &guarded.claim,
            json!({ "retire_session_id": removed_id }),
        )
        .await?;
        let id = id_val
            .as_str()
            .ok_or_else(|| QaError::new("missing id"))?;
        let initial = inspect(id, &admin).await?;
        let original_schedule = live_schedule(&guarded.job).await?;
        db.sql(&format!(
            "insert into private.course_attendance_audit(session_id,user_id,actor_id,new_state,reason)
    values ({},{},{},'{{\"state\":\"present\"}}','Fictional evidence added after draft');",
            q(&guarded.first),
            q(&lecturer),
            q(&admin),
        ))
        .await?;
        let initial_ver = initial["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing initial.version"))?;
        let err = action(&admin, id, "apply_direct_correction", initial_ver, None)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        assert_eq!(live_schedule(&guarded.job).await?, original_schedule);

        let fee_only = seed(6, "fixed_total", 2000.0, 2000.0, true).await?;
        let original_fee_schedule = live_schedule(&fee_only.job).await?;
        let fee_changes = json!({
            "direct_fee_correction": true,
            "amount": 950,
            "total_amount": 1900,
            "rate_unit": "per_day",
        });
        let fee_candidates = rpc_text_json(&db, &admin, "changeable_assignments", &[]).await?;
        let fee_entry = fee_candidates
            .as_array()
            .ok_or_else(|| QaError::new("expected fee_candidates array"))?
            .iter()
            .find(|c| c["claim_id"].as_str() == Some(fee_only.claim.as_str()))
            .ok_or_else(|| QaError::new("missing fee_only candidate"))?;
        assert_eq!(fee_entry["can_direct_fee_correct"], json!(true));
        let err = save(&lecturer, &fee_only.claim, fee_changes.clone())
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let mut bad_fee_changes = fee_changes.clone();
        bad_fee_changes["terms"] = json!("Altered original terms");
        let err = save(&admin, &fee_only.claim, bad_fee_changes)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let fee_request_val = save(&admin, &fee_only.claim, fee_changes).await?;
        let fee_request = fee_request_val
            .as_str()
            .ok_or_else(|| QaError::new("expected fee_request id"))?;
        let fee_draft = inspect(fee_request, &admin).await?;
        assert_eq!(fee_draft["can_submit"], json!(false));
        assert_eq!(fee_draft["direct_fee_correction"], json!(true));
        let fee_ver = fee_draft["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing fee_draft.version"))?;
        let err = action(&admin, fee_request, "submit", fee_ver, None)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        action(&admin, fee_request, "apply_direct_correction", fee_ver, None).await?;
        let applied_fee = inspect(fee_request, &admin).await?;
        assert_eq!(applied_fee["proposed"]["total_amount"].as_f64(), Some(1900.0));
        assert_eq!(applied_fee["proposed"]["rate_unit"], "per_day");
        assert_eq!(live_schedule(&fee_only.job).await?, original_fee_schedule);

        let consented = seed(7, "fixed_total", 2000.0, 2000.0, true).await?;
        let consented_slots = original_slots(&consented.claim).await?;
        let consented_slot_id = consented_slots[0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing consented_slot.id"))?;
        let consent_request_val = save(
            &admin,
            &consented.claim,
            json!({ "retire_session_id": consented_slot_id }),
        )
        .await?;
        let consent_request = consent_request_val
            .as_str()
            .ok_or_else(|| QaError::new("expected consent_request id"))?;
        let v = inspect(consent_request, &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?;
        action(&admin, consent_request, "submit", v, None).await?;
        let v = inspect(consent_request, &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?;
        action(&admin, consent_request, "accept", v, None).await?;
        let v = inspect(consent_request, &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?;
        let err = action(&admin, consent_request, "apply", v, None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let v = inspect(consent_request, &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?;
        action(&lecturer, consent_request, "accept", v, None).await?;
        let v = inspect(consent_request, &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?;
        action(&admin, consent_request, "apply", v, None).await?;
        let consent_receipt = inspect(consent_request, &admin).await?;
        assert_eq!(consent_receipt["applied_as_correction"], json!(false));
        assert_eq!(consent_receipt["manager_approved"], json!(true));
        assert_eq!(consent_receipt["lecturer_approved"], json!(true));

        let schedule_only = seed(8, "fixed_total", 2000.0, 2000.0, true).await?;
        let original_schedule_only = live_schedule(&schedule_only.job).await?;
        let offset = |stamp: &str| -> Result<String, QaError> {
            format_utc_millis(parse_ts_ms(stamp)? + 3_600_000)
        };
        let shifted_sessions: Vec<Value> = original_schedule_only
            .as_array()
            .ok_or_else(|| QaError::new("expected original_schedule_only array"))?
            .iter()
            .map(|slot| {
                Ok(json!({
                    "starts_at": offset(slot["starts_at"].as_str().unwrap_or(""))?,
                    "ends_at": offset(slot["ends_at"].as_str().unwrap_or(""))?,
                }))
            })
            .collect::<Result<Vec<_>, QaError>>()?;
        let schedule_request_val = save(
            &admin,
            &schedule_only.claim,
            json!({ "sessions": shifted_sessions }),
        )
        .await?;
        let schedule_request = schedule_request_val
            .as_str()
            .ok_or_else(|| QaError::new("expected schedule_request id"))?;
        let schedule_draft = inspect(schedule_request, &admin).await?;
        assert_eq!(schedule_draft["can_apply_direct_correction"], json!(true));
        let schedule_ver = schedule_draft["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing schedule_draft.version"))?;

        // An unrelated role with jobs.manage can read the legacy management record,
        // but cannot use the explicit staff correction operation.
        db.sql("insert into public.role_permissions(role,permission) values ('lecturer','jobs.manage') on conflict do nothing")
            .await?;
        assert_eq!(
            inspect(schedule_request, &outsider).await?["can_apply_direct_correction"],
            json!(false)
        );
        let err = action(
            &outsider,
            schedule_request,
            "apply_direct_correction",
            schedule_ver,
            None,
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = save(
            &lecturer,
            &guarded.claim,
            json!({ "retire_session_id": removed_id }),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        action(
            &admin,
            schedule_request,
            "apply_direct_correction",
            schedule_ver,
            None,
        )
        .await?;
        let corrected_schedule = live_schedule(&schedule_only.job).await?;
        let actual_mapped: Vec<(&str, &str, i64)> = corrected_schedule
            .as_array()
            .ok_or_else(|| QaError::new("expected corrected_schedule array"))?
            .iter()
            .map(|r| {
                Ok((
                    r["course"].as_str().unwrap_or(""),
                    r["offer"].as_str().unwrap_or(""),
                    parse_ts_ms(r["starts_at"].as_str().unwrap_or(""))?,
                ))
            })
            .collect::<Result<Vec<_>, QaError>>()?;
        let expected_mapped: Vec<(&str, &str, i64)> = original_schedule_only
            .as_array()
            .ok_or_else(|| QaError::new("expected original_schedule_only array"))?
            .iter()
            .map(|r| {
                Ok((
                    r["course"].as_str().unwrap_or(""),
                    r["offer"].as_str().unwrap_or(""),
                    parse_ts_ms(&offset(r["starts_at"].as_str().unwrap_or(""))?)?,
                ))
            })
            .collect::<Result<Vec<_>, QaError>>()?;
        assert_eq!(actual_mapped, expected_mapped);

        let standalone = seed(9, "per_hour", 100.0, 225.0, false).await?;
        let standalone_slots = original_slots(&standalone.claim).await?;
        let corrected_slots: Vec<Value> = standalone_slots
            .as_array()
            .ok_or_else(|| QaError::new("expected standalone_slots array"))?
            .iter()
            .enumerate()
            .map(|(idx, slot)| {
                let starts_at = slot["starts_at"].as_str().unwrap_or("").to_owned();
                let raw_ends_at = slot["ends_at"].as_str().unwrap_or("");
                let ends_at = if idx == 0 {
                    offset(raw_ends_at)?
                } else {
                    raw_ends_at.to_owned()
                };
                Ok(json!({ "starts_at": starts_at, "ends_at": ends_at }))
            })
            .collect::<Result<Vec<_>, QaError>>()?;
        let standalone_candidates =
            rpc_text_json(&db, &admin, "changeable_assignments", &[]).await?;
        let standalone_entry = standalone_candidates
            .as_array()
            .ok_or_else(|| QaError::new("expected changeable_assignments array"))?
            .iter()
            .find(|c| c["claim_id"].as_str() == Some(standalone.claim.as_str()))
            .ok_or_else(|| QaError::new("missing standalone candidate"))?;
        assert_eq!(standalone_entry["can_direct_schedule_correct"], json!(true));
        let err = save(
            &admin,
            &standalone.claim,
            json!({ "sessions": corrected_slots }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let err = save(
            &admin,
            &standalone.claim,
            json!({ "direct_schedule_correction": true, "sessions": &corrected_slots[1..] }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let standalone_request_val = save(
            &admin,
            &standalone.claim,
            json!({ "direct_schedule_correction": true, "sessions": corrected_slots }),
        )
        .await?;
        let standalone_request = standalone_request_val
            .as_str()
            .ok_or_else(|| QaError::new("expected standalone_request id"))?;
        let standalone_draft = inspect(standalone_request, &admin).await?;
        assert_eq!(standalone_draft["can_apply_direct_correction"], json!(true));
        assert_eq!(standalone_draft["can_submit"], json!(false));
        assert_eq!(standalone_draft["proposed"]["total_amount"].as_f64(), Some(325.0));
        let standalone_ver = standalone_draft["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing standalone_draft.version"))?;
        action(
            &admin,
            standalone_request,
            "apply_direct_correction",
            standalone_ver,
            None,
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select (private.effective_assignment({})->>'total_amount')::numeric = 325",
                q(&standalone.claim)
            ))
            .await?,
            "t"
        );
        let standalone_fee_val = save(
            &admin,
            &standalone.claim,
            json!({ "direct_fee_correction": true, "amount": 110, "total_amount": 357.5 }),
        )
        .await?;
        let standalone_fee = standalone_fee_val
            .as_str()
            .ok_or_else(|| QaError::new("expected standalone_fee id"))?;
        let fee_ver = inspect(standalone_fee, &admin).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing standalone_fee.version"))?;
        action(
            &admin,
            standalone_fee,
            "apply_direct_correction",
            fee_ver,
            None,
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select (private.effective_assignment({})->>'total_amount')::numeric = 357.50",
                q(&standalone.claim)
            ))
            .await?,
            "t"
        );

        let foreign_link = seed(10, "fixed_total", 2000.0, 2000.0, true).await?;
        let foreign_slots = original_slots(&foreign_link.claim).await?;
        let foreign_slot_id = foreign_slots[0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing foreign_linked_slot.id"))?;
        let other_job = random_uuid();
        db.sql(&format!(
            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
    values({},'Unrelated fictional offer','Fictional company','onsite','draft',20,20,'EUR','fixed_total','Terms');
    insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
      select {},id,starts_at,ends_at from public.course_sessions where id={};",
            q(&other_job),
            q(&other_job),
            q(&foreign_link.first),
        ))
        .await?;
        let err = save(
            &admin,
            &foreign_link.claim,
            json!({ "retire_session_id": foreign_slot_id }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_sessions where job_id={}",
                q(&other_job)
            ))
            .await?,
            "1"
        );
        println!(
            "PASS exact future linked-slot retirement, recalculated effective amounts, immediate staff audit and late evidence"
        );
        Ok(())
    })
    .await
    .expect("db_linked_assignment_retirement failed");
}
