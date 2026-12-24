//! Verify direct staff edits over real, disposable SQL claims and retained evidence.
//!
//! Ported from `scripts/staff-assignment-direct-edit-db-tests.mjs`.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Map, Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            na == nb
                || match (na.as_f64(), nb.as_f64()) {
                    (Some(fa), Some(fb)) => fa == fb,
                    _ => false,
                }
        }
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_eq(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_eq(v, vb)))
        }
        _ => a == b,
    }
}

fn assert_json_eq(actual: &Value, expected: &Value) {
    assert!(
        json_eq(actual, expected),
        "JSON values differ:\n  actual:   {actual}\n  expected: {expected}"
    );
}

fn format_utc_iso_millis(ts: Timestamp) -> String {
    let dt = TimeZone::UTC.to_datetime(ts);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
    )
}

fn interval(day: u8, offset_hours: i64) -> Result<Value, QaError> {
    let day_i8 = i8::try_from(day).map_err(|e| QaError::new(format!("invalid day: {e}")))?;
    let date =
        Date::new(2041, 1, day_i8).map_err(|e| QaError::new(format!("invalid date: {e}")))?;
    let midnight = TimeZone::UTC
        .to_timestamp(date.at(0, 0, 0, 0))
        .map_err(|e| QaError::new(format!("invalid timestamp: {e}")))?;
    let start = midnight
        .checked_add(SignedDuration::from_hours(9 + offset_hours))
        .map_err(|e| QaError::new(format!("invalid start timestamp: {e}")))?;
    let end = start
        .checked_add(SignedDuration::from_hours(1))
        .map_err(|e| QaError::new(format!("invalid end timestamp: {e}")))?;
    Ok(json!({
        "starts_at": format_utc_iso_millis(start),
        "ends_at": format_utc_iso_millis(end),
    }))
}

fn merge_object(base: &Value, extra: Value) -> Value {
    let mut map = match base {
        Value::Object(m) => m.clone(),
        _ => Map::new(),
    };
    if let Value::Object(extra_map) = extra {
        for (k, v) in extra_map {
            map.insert(k, v);
        }
    }
    Value::Object(map)
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    let raw = db
        .actor(
            who,
            &format!("select to_jsonb(public.{name}({}))", args.join(",")),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

#[tokio::test]
async fn db_staff_assignment_direct_edit() {
    if !qa::require_portal_test_mode("db_staff_assignment_direct_edit") {
        return;
    }

    with_default_test_database("staff_assignment_direct_edit", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let organisation = random_uuid();
        let topic = random_uuid();

        let roles = [
            (&admin, "admin"),
            (&manager, "management"),
            (&teacher, "lecturer"),
        ];
        let user_values = roles
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)\n\
             values {user_values};\n\
             insert into public.user_roles(user_id,role)\n\
             values {role_values};\n\
             insert into public.organisations(id,name) values({},'Fictional direct-edit academy');\n\
             insert into public.topics(id,label_de,label_en,kind) values({},'Fiktives Thema','Fictional topic','topic')",
            q(&organisation),
            q(&topic),
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[teacher.as_str()], true).await?;

        let snapshot = |who: &str, job: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let job = job.to_owned();
            async move { rpc(&db, &who, "job_direct_edit_snapshot", &[q(&job)]).await }
        };
        let apply = |who: &str, job: &str, version: i64, values: Value, key: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let job = job.to_owned();
            let key = key.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "apply_job_direct_edit",
                    &[
                        q(&job),
                        version.to_string(),
                        q(&key),
                        q(&values.to_string()),
                        q("Fictional approved operational change"),
                    ],
                )
                .await
            }
        };

        let draft = json!({
            "title": "Fictional teaching assignment",
            "customer_name": "Fictional academy",
            "description": "Fictional teaching details",
            "location": "Fictional classroom",
            "delivery_type": "onsite",
            "time_zone": "Europe/Berlin",
            "status": "draft",
            "amount": 100,
            "total_amount": 100,
            "currency": "AUD",
            "rate_unit": "fixed_total",
            "terms": "Original terms",
            "requires_contract": false,
            "topic_ids": [],
        });

        let accept = |job: &str| {
            let db = db.clone();
            let teacher = teacher.clone();
            let job = job.to_owned();
            async move {
                let terms = db
                    .actor(
                        &teacher,
                        &format!(
                            "select item->>'terms_version'\n\
                             from jsonb_array_elements(public.job_offers()) item where item->>'id'={}",
                            q(&job)
                        ),
                    )
                    .await?;
                assert!(!terms.is_empty());
                let claim = rpc(
                    &db,
                    &teacher,
                    "claim_job",
                    &[q(&job), q(&random_uuid()), terms],
                )
                .await?;
                assert_eq!(claim["status"], json!("confirmed"));
                let claim_id = claim["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("claim missing claim_id"))?
                    .to_owned();
                Ok::<String, QaError>(claim_id)
            }
        };

        let vacant_val = rpc(
            &db,
            &admin,
            "create_job",
            &[q(&merge_object(&draft, json!({ "sessions": [interval(10, 0)?] })).to_string())],
        )
        .await?;
        let vacant = vacant_val
            .as_str()
            .ok_or_else(|| QaError::new("create_job must return uuid"))?
            .to_owned();
        let vacant_before = snapshot(&admin, &vacant).await?;
        assert_eq!(vacant_before["assignment_id"], Value::Null);
        let vacant_before_ver = vacant_before["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("vacant_before missing version"))?;

        let vacant_values = json!({
            "title": "Fictional edited offer",
            "description": "Revised fictional description",
            "terms": "Updated prospective terms",
            "topic_ids": [topic],
            "requires_contract": true,
            "amount": 120,
            "status": "published",
        });
        let vacant_key = random_uuid();
        let vacant_receipt = apply(
            &admin,
            &vacant,
            vacant_before_ver,
            vacant_values.clone(),
            &vacant_key,
        )
        .await?;
        assert!(
            vacant_receipt["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("vacant_receipt missing version"))?
                > vacant_before_ver
        );
        assert_json_eq(
            &apply(
                &admin,
                &vacant,
                vacant_before_ver,
                vacant_values.clone(),
                &vacant_key,
            )
            .await?,
            &vacant_receipt,
        );
        assert_eq!(
            db.sql(&format!(
                "select octet_length(request_digest)\n\
                 from private.job_direct_edit_receipts\n\
                 where actor_id={} and request_id={}",
                q(&admin),
                q(&vacant_key)
            ))
            .await?,
            "32"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.deletion_selector(\n\
                   private.deletion_scope('account',{}),'private.job_direct_edit_receipts')",
                q(&admin)
            ))
            .await?,
            format!("(x.actor_id='{admin}'::uuid)")
        );
        let updated_vacant = snapshot(&admin, &vacant).await?;
        assert_json_eq(&updated_vacant["fields"]["total_amount"], &json!(120));
        for (field, value) in vacant_values
            .as_object()
            .ok_or_else(|| QaError::new("vacant_values must be object"))?
        {
            assert_json_eq(&updated_vacant["fields"][field], value);
        }
        let err = apply(
            &admin,
            &vacant,
            vacant_before_ver,
            json!({ "title": "Stale title" }),
            &random_uuid(),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let hourly_val = rpc(
            &db,
            &admin,
            "create_job",
            &[q(&merge_object(
                &draft,
                json!({
                    "rate_unit": "per_hour",
                    "total_amount": 200,
                    "sessions": [interval(11, 0)?, interval(12, 0)?],
                }),
            )
            .to_string())],
        )
        .await?;
        let hourly = hourly_val
            .as_str()
            .ok_or_else(|| QaError::new("hourly create_job must return uuid"))?
            .to_owned();
        let hourly_before = snapshot(&admin, &hourly).await?;
        let hourly_before_ver = hourly_before["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("hourly_before missing version"))?;
        apply(
            &admin,
            &hourly,
            hourly_before_ver,
            json!({ "amount": 105 }),
            &random_uuid(),
        )
        .await?;
        let hourly_after = snapshot(&admin, &hourly).await?;
        assert_json_eq(
            &json!([hourly_after["fields"]["amount"], hourly_after["fields"]["total_amount"]]),
            &json!([105, 200]),
        );
        println!("PASS Draft content, prospective compensation, contract, topics and publication update atomically");

        let job_val = rpc(
            &db,
            &admin,
            "create_job",
            &[q(&merge_object(
                &draft,
                json!({
                    "title": "Fictional accepted linked teaching block",
                    "status": "published",
                    "sessions": [interval(15, 0)?, interval(16, 0)?],
                }),
            )
            .to_string())],
        )
        .await?;
        let job = job_val
            .as_str()
            .ok_or_else(|| QaError::new("create_job must return uuid"))?
            .to_owned();
        let claim = accept(&job).await?;
        let before = snapshot(&manager, &job).await?;
        assert_eq!(before["assignment_id"], json!(claim));
        let before_ver = before["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("before missing version"))?;

        let original = db
            .sql(&format!(
                "select to_jsonb(c) from public.job_claims c where id={}",
                q(&claim)
            ))
            .await?;
        let retained = db
            .sql(&format!(
                "select id from public.assignment_sessions where claim_id={}\n\
                 order by starts_at limit 1",
                q(&claim)
            ))
            .await?;
        let retained_course = db
            .sql(&format!(
                "select course_session_id from public.job_sessions where job_id={}\n\
                 order by starts_at limit 1",
                q(&job)
            ))
            .await?;
        let amendment_values = json!({
            "title": "Fictional revised accepted teaching block",
            "description": "Revised accepted description",
            "terms": "Current published terms",
            "total_amount": 125,
            "sessions": [interval(15, 0)?, interval(17, 0)?, interval(18, 0)?],
        });
        let err = apply(
            &teacher,
            &job,
            before_ver,
            amendment_values.clone(),
            &random_uuid(),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let key = random_uuid();
        let receipt = apply(&admin, &job, before_ver, amendment_values.clone(), &key).await?;
        assert_eq!(receipt["assignment_id"], json!(claim));
        let amendment_id = receipt["amendment_id"]
            .as_str()
            .ok_or_else(|| QaError::new("receipt missing amendment_id"))?
            .to_owned();
        assert!(!amendment_id.is_empty());
        let receipt_ver = receipt["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("receipt missing version"))?;
        assert_json_eq(
            &apply(&admin, &job, before_ver, amendment_values.clone(), &key).await?,
            &receipt,
        );
        let err = apply(
            &admin,
            &job,
            before_ver,
            merge_object(&amendment_values, json!({ "amount": 126 })),
            &key,
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(
            db.sql(&format!(
                "select to_jsonb(c) from public.job_claims c where id={}",
                q(&claim)
            ))
            .await?,
            original
        );
        assert_eq!(
            db.sql(&format!(
                "select amount from public.job_claims where id={}",
                q(&claim)
            ))
            .await?,
            "100.00"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.effective_assignment({})->>'amount'",
                q(&claim)
            ))
            .await?,
            "125"
        );

        let dashboard = rpc(&db, &teacher, "job_dashboard", &[]).await?;
        let upcoming = dashboard["next_assignments"]
            .as_array()
            .ok_or_else(|| QaError::new("next_assignments must be array"))?;
        let matching_entry = upcoming
            .iter()
            .find(|entry| entry["job"]["id"] == job)
            .ok_or_else(|| QaError::new("missing job in teacher next_assignments"))?;
        assert_json_eq(
            &matching_entry["accepted_fee"],
            &json!({ "total_amount": 125, "currency": draft["currency"] }),
        );

        let staff_dashboard = rpc(&db, &admin, "job_dashboard", &[]).await?;
        let staff_upcoming = staff_dashboard["next_assignments"]
            .as_array()
            .ok_or_else(|| QaError::new("staff next_assignments must be array"))?;
        assert!(staff_upcoming.iter().all(|entry| entry["job"]["id"] != job));

        assert_eq!(
            db.sql(&format!(
                "select status||'|'||staff_direct||'|'||(lecturer_approved_at is null)\n\
                 from private.assignment_change_requests where claim_id={}",
                q(&claim)
            ))
            .await?,
            "applied|true|true"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.assignment_amendments where claim_id={}",
                q(&claim)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select amendment.approval_mode||'|'||event.action\n\
                 from private.assignment_amendments amendment\n\
                 join private.assignment_change_events event on event.change_id=amendment.change_id\n\
                 where amendment.id={}",
                q(&amendment_id)
            ))
            .await?,
            "staff_correction|apply_staff_direct"
        );
        assert_eq!(
            db.sql(&format!(
                "select id from public.assignment_sessions where claim_id={}\n\
                 and released_at is null order by starts_at limit 1",
                q(&claim)
            ))
            .await?,
            retained
        );
        assert_eq!(
            db.sql(&format!(
                "select course_session_id from public.job_sessions where job_id={}\n\
                 order by starts_at limit 1",
                q(&job)
            ))
            .await?,
            retained_course
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions\n\
                 where claim_id={} and released_at is null",
                q(&claim)
            ))
            .await?,
            "3"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.shared_course_retired_sessions r\n\
                 join private.assignment_amendments a on a.change_id=r.group_id where a.id={}",
                q(&amendment_id)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            snapshot(&admin, &job).await?["fields"]["title"],
            amendment_values["title"]
        );
        let err = apply(
            &admin,
            &job,
            receipt_ver,
            json!({ "amount": 125, "total_amount": 126 }),
            &random_uuid(),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        println!("PASS Direct accepted revision preserves the prior agreement and unchanged session IDs without recording lecturer consent");

        let overlap = interval(19, 0)?;
        db.sql(&format!(
            "insert into public.personal_events(user_id,title,starts_at,ends_at)\n\
             values({},'Fictional calendar commitment',{},{})",
            q(&teacher),
            q(overlap["starts_at"].as_str().unwrap()),
            q(overlap["ends_at"].as_str().unwrap()),
        ))
        .await?;
        let after = snapshot(&admin, &job).await?;
        let after_ver = after["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("after missing version"))?;
        let err = apply(
            &admin,
            &job,
            after_ver,
            json!({ "sessions": [overlap] }),
            &random_uuid(),
        )
        .await
        .expect_err("expected 23P01");
        assert!(err.matches("23P01"), "{err}");
        let err = apply(
            &admin,
            &job,
            after_ver,
            json!({ "status": "archived" }),
            &random_uuid(),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        assert_json_eq(&snapshot(&admin, &job).await?, &after);

        let linked_id = db
            .sql(&format!(
                "select course_session_id from public.job_sessions where job_id={}\n\
                 order by starts_at desc limit 1",
                q(&job)
            ))
            .await?;
        db.sql(&format!(
            "insert into private.course_attendance(session_id,user_id,state,register_status)\n\
             values({},{},'attended','present')",
            q(&linked_id),
            q(&teacher),
        ))
        .await?;
        let err = apply(
            &admin,
            &job,
            after_ver,
            json!({ "sessions": [interval(15, 0)?, interval(17, 0)?] }),
            &random_uuid(),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        assert_json_eq(&snapshot(&admin, &job).await?, &after);
        println!("PASS Existing calendar commitments, retained attendance and protected status reject the whole edit");

        let mut commission_input = draft
            .as_object()
            .ok_or_else(|| QaError::new("draft must be object"))?
            .clone();
        commission_input.remove("amount");
        commission_input.remove("total_amount");
        commission_input.remove("customer_name");
        let commission_payload = merge_object(
            &Value::Object(commission_input),
            json!({
                "title": "Fictional commissioned offer",
                "status": "draft",
                "gross_amount": 300,
                "gross_total_amount": 300,
                "sessions": [interval(25, 0)?],
            }),
        );
        let commission_val = rpc(
            &db,
            &admin,
            "create_commission_job",
            &[
                q(&organisation),
                q(&commission_payload.to_string()),
                "null".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await?;
        let commission = commission_val
            .as_str()
            .ok_or_else(|| QaError::new("create_commission_job must return uuid"))?
            .to_owned();
        let mut commercial = snapshot(&admin, &commission).await?;
        let commercial_ver = commercial["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("commercial missing version"))?;
        let err = apply(
            &manager,
            &commission,
            commercial_ver,
            json!({ "gross_amount": 310, "gross_total_amount": 310 }),
            &random_uuid(),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let published = apply(
            &admin,
            &commission,
            commercial_ver,
            json!({ "gross_amount": 320, "status": "published" }),
            &random_uuid(),
        )
        .await?;
        assert_json_eq(
            &snapshot(&admin, &commission).await?["fields"]["gross_total_amount"],
            &json!(320),
        );
        assert_eq!(
            snapshot(&manager, &commission).await?["fields"]["gross_total_amount"],
            Value::Null
        );
        assert_eq!(
            snapshot(&manager, &commission).await?["compensation_cap"],
            Value::Null
        );
        assert_eq!(published["assignment_id"], Value::Null);

        let commissioned_claim = accept(&commission).await?;
        commercial = snapshot(&admin, &commission).await?;
        assert_json_eq(&commercial["fields"]["gross_amount"], &json!(320));
        let scoped = snapshot(&manager, &commission).await?;
        assert_eq!(scoped["can_edit_compensation"], json!(true));
        assert_eq!(scoped["can_edit_gross"], json!(false));
        assert_eq!(scoped["fields"]["gross_amount"], Value::Null);
        assert_eq!(scoped["fields"]["gross_total_amount"], Value::Null);
        assert_json_eq(&scoped["fields"]["amount"], &commercial["fields"]["amount"]);
        assert_json_eq(
            &scoped["compensation_cap"],
            &json!({
                "amount": 320,
                "total_amount": 320,
                "currency": "AUD",
            }),
        );

        let err = rpc(
            &db,
            &manager,
            "save_assignment_change",
            &[
                "null".to_owned(),
                q(&commissioned_claim),
                q(&json!({
                    "reason": "Fictional request with a net fee",
                    "changes": { "amount": 171, "total_amount": 171 },
                })
                .to_string()),
                "0".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await
        .expect_err("expected 22023 Individual agreements are fixed");
        assert!(
            err.message.lines().any(|line| line
                .find("22023")
                .is_some_and(|idx| line[idx..].contains("Individual agreements are fixed"))),
            "{err}"
        );

        let scoped_ver = scoped["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("scoped missing version"))?;
        let err = apply(
            &manager,
            &commission,
            scoped_ver,
            json!({ "amount": 321 }),
            &random_uuid(),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let company_price = db
            .sql(&format!(
                "select to_jsonb(ledger) from private.claim_revenue_ledger ledger where claim_id={}",
                q(&commissioned_claim)
            ))
            .await?;
        let management_key = random_uuid();
        let management_change = json!({
            "amount": 171,
            "sessions": [interval(26, 0)?, interval(27, 0)?],
        });
        let adjusted = apply(
            &manager,
            &commission,
            scoped_ver,
            management_change.clone(),
            &management_key,
        )
        .await?;
        assert_json_eq(
            &apply(
                &manager,
                &commission,
                scoped_ver,
                management_change.clone(),
                &management_key,
            )
            .await?,
            &adjusted,
        );
        let adjusted_amendment_id = adjusted["amendment_id"]
            .as_str()
            .ok_or_else(|| QaError::new("adjusted missing amendment_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select state.gross_total_amount||'|'||state.lecturer_net_total_amount||'|'||event.approval_mode\n\
                 from private.assignment_financial_amendments state join private.assignment_amendments event on event.id=state.amendment_id\n\
                 where state.amendment_id={}",
                q(adjusted_amendment_id)
            ))
            .await?,
            "320.00|171.00|staff_correction"
        );
        assert_eq!(
            db.sql(&format!(
                "select to_jsonb(ledger) from private.claim_revenue_ledger ledger where claim_id={}",
                q(&commissioned_claim)
            ))
            .await?,
            company_price
        );

        db.sql("delete from public.role_permissions where role='management' and permission='finance.manage'")
            .await?;
        assert_eq!(
            snapshot(&manager, &commission).await?["compensation_cap"],
            Value::Null
        );
        let err = apply(
            &manager,
            &commission,
            scoped_ver,
            management_change,
            &management_key,
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        db.sql("insert into public.role_permissions(role,permission) values('management','finance.manage')")
            .await?;
        commercial = snapshot(&admin, &commission).await?;
        let commercial_ver = commercial["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("commercial missing version"))?;
        let err = apply(
            &admin,
            &commission,
            commercial_ver,
            json!({ "gross_total_amount": 400 }),
            &random_uuid(),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let commissioned_receipt = apply(
            &admin,
            &commission,
            commercial_ver,
            json!({
                "amount": 170,
                "sessions": [interval(26, 0)?, interval(27, 0)?],
            }),
            &random_uuid(),
        )
        .await?;
        assert_eq!(
            commissioned_receipt["assignment_id"],
            json!(commissioned_claim)
        );
        let commissioned_amendment_id = commissioned_receipt["amendment_id"]
            .as_str()
            .ok_or_else(|| QaError::new("commissioned_receipt missing amendment_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select gross_total_amount||'|'||lecturer_net_total_amount\n\
                 from private.assignment_financial_amendments where amendment_id={}",
                q(commissioned_amendment_id)
            ))
            .await?,
            "320.00|170.00"
        );
        println!("PASS Commissioned draft gross and accepted net follow their distinct native finance authority");

        let mut billed = snapshot(&admin, &commission).await?;
        let billed_ver = billed["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("billed missing version"))?;
        let managed = apply(
            &manager,
            &commission,
            billed_ver,
            json!({ "title": "Fictional operational edit by management" }),
            &random_uuid(),
        )
        .await?;
        assert_eq!(managed["assignment_id"], json!(commissioned_claim));
        billed = snapshot(&admin, &commission).await?;
        let billed_ver = billed["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("billed missing version"))?;

        let document = random_uuid();
        let version = random_uuid();
        let upload = random_uuid();
        let obj_path = format!("{admin}/{version}");
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n\
             values({},{},{},'personal','material','Fictional invoice.pdf','application/pdf',100,'clean',{});\n\
             insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\n\
             values({},{},{},{},1,{},'Fictional invoice.pdf','application/pdf',100,'clean',repeat('c',64));\n\
             update public.documents set current_version_id={} where id={}",
            q(&document),
            q(&admin),
            q(&admin),
            q(&upload),
            q(&version),
            q(&document),
            q(&admin),
            q(&upload),
            q(&obj_path),
            q(&version),
            q(&document),
        ))
        .await?;
        let invoice = rpc(
            &db,
            &admin,
            "register_customer_invoice",
            &[
                q(&json!({
                    "claim_ids": [commissioned_claim],
                    "number": "FICTIONAL-STAFF-EDIT-001",
                    "issued_on": "2025-01-01",
                    "due_on": "2025-02-01",
                    "currency": "AUD",
                    "total_amount": "320.00",
                    "difference_reason": "",
                    "document_version_id": version,
                })
                .to_string()),
                q(&random_uuid()),
            ],
        )
        .await?;
        let err = apply(
            &admin,
            &commission,
            billed_ver,
            json!({ "title": "After billing" }),
            &random_uuid(),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        assert_json_eq(&snapshot(&admin, &commission).await?, &billed);

        let scoped_billed = snapshot(&manager, &commission).await?;
        assert_eq!(scoped_billed["compensation_cap"], Value::Null);
        assert_eq!(scoped_billed["can_edit_compensation"], json!(false));
        let scoped_billed_ver = scoped_billed["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("scoped_billed missing version"))?;
        let err = apply(
            &manager,
            &commission,
            scoped_billed_ver,
            json!({ "amount": 125 }),
            &random_uuid(),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let invoice_id = invoice["id"]
            .as_str()
            .ok_or_else(|| QaError::new("invoice missing id"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.accounting_customer_items\n\
                 where invoice_id={} and claim_id={}",
                q(invoice_id),
                q(&commissioned_claim)
            ))
            .await?,
            "1"
        );

        // A real claim cannot be created after start; seed a retained elapsed
        // assignment to exercise that guard independently of invoice/attendance.
        let elapsed_job = random_uuid();
        let elapsed_claim = random_uuid();
        let earlier_start = "2020-03-01T10:00:00Z";
        let earlier_end = "2020-03-01T11:00:00Z";
        db.sql(&format!(
            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,created_by)\n\
             values({},'Fictional delivered assignment','Fictional company','onsite','filled',100,100,'AUD','fixed_total','Original terms',{});\n\
             insert into public.job_sessions(job_id,starts_at,ends_at) values({},{},{});\n\
             insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)\n\
               values({},{},{},{},100,100,'AUD','fixed_total','Original terms',1);\n\
             insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n\
               values({},{},{},{})",
            q(&elapsed_job),
            q(&admin),
            q(&elapsed_job),
            q(earlier_start),
            q(earlier_end),
            q(&elapsed_claim),
            q(&elapsed_job),
            q(&teacher),
            q(&random_uuid()),
            q(&elapsed_claim),
            q(&teacher),
            q(earlier_start),
            q(earlier_end),
        ))
        .await?;
        let elapsed = snapshot(&admin, &elapsed_job).await?;
        let elapsed_ver = elapsed["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("elapsed missing version"))?;
        let err = apply(
            &admin,
            &elapsed_job,
            elapsed_ver,
            json!({ "sessions": [interval(30, 0)?] }),
            &random_uuid(),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        assert_json_eq(&snapshot(&admin, &elapsed_job).await?, &elapsed);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.assignment_amendments where claim_id={}",
                q(&elapsed_claim)
            ))
            .await?,
            "0"
        );
        println!("PASS Invoiced and elapsed history reject a direct edit and preserve the original business evidence");
        Ok(())
    })
    .await
    .expect("db_staff_assignment_direct_edit failed");
}
