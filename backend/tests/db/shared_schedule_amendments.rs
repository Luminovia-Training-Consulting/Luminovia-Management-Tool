//! Ported from `scripts/shared-schedule-amendments-db-tests.mjs`.
//! Verifies independent shared schedule consent and all-or-nothing application on the migrated database.

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::format_utc_millis;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;
use jiff::Timestamp;
use serde_json::{Value, json};

const DAY_MS: i64 = 86_400_000;

fn parse_ts_ms(raw: &str) -> Result<i64, QaError> {
    raw.parse::<Timestamp>()
        .map(|ts| ts.as_millisecond())
        .map_err(|e| QaError::new(format!("invalid timestamp {raw:?}: {e}")))
}

fn format_rpc_arg(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::String(s) => q(s),
        Value::Array(_) | Value::Object(_) => q(&value.to_string()),
    }
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    function_name: &str,
    args: &[Value],
) -> Result<Value, QaError> {
    let values = args
        .iter()
        .map(format_rpc_arg)
        .collect::<Vec<_>>()
        .join(",");
    db.actor_json(
        who,
        &format!("select to_jsonb(public.{function_name}({values}))"),
    )
    .await
}

fn json_f64(value: &Value) -> Result<f64, QaError> {
    value
        .as_f64()
        .ok_or_else(|| QaError::new(format!("expected numeric JSON value, got {value}")))
}

fn add_num(value: &Value, delta: i64) -> Result<Value, QaError> {
    if let Some(i) = value.as_i64() {
        Ok(json!(i + delta))
    } else if let Some(f) = value.as_f64() {
        Ok(json!(f + delta as f64))
    } else {
        Err(QaError::new(format!(
            "expected numeric JSON value, got {value}"
        )))
    }
}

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

fn move_sessions(rows: &[Value], days: f64) -> Result<Vec<Value>, QaError> {
    let offset_ms = (days * DAY_MS as f64).round() as i64;
    rows.iter()
        .map(|slot| {
            let starts = slot["starts_at"]
                .as_str()
                .ok_or_else(|| QaError::new("missing starts_at"))?;
            let ends = slot["ends_at"]
                .as_str()
                .ok_or_else(|| QaError::new("missing ends_at"))?;
            Ok(json!({
                "starts_at": format_utc_millis(parse_ts_ms(starts)? + offset_ms)?,
                "ends_at": format_utc_millis(parse_ts_ms(ends)? + offset_ms)?,
            }))
        })
        .collect()
}

async fn create_and_claim_job(
    db: &TestDatabase,
    run: &str,
    manager: &str,
    lecturer: &str,
    total: i64,
    currency: &str,
    rate_unit: &str,
) -> Result<String, QaError> {
    let job_id = random_uuid();
    db.sql(&format!(
        "insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,
        amount,total_amount,currency,rate_unit,terms,created_by)
      values ({},{},'Fictional workshop offer','Fictional course organisation',
        'onsite','published',{total},{total},{},{},'Retained fictional terms',{});
      insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
        select {},id,starts_at,ends_at from public.course_sessions where course_run_id={};",
        q(&job_id),
        q(run),
        q(currency),
        q(rate_unit),
        q(manager),
        q(&job_id),
        q(run),
    ))
    .await?;
    let receipt = rpc(
        db,
        lecturer,
        "claim_job",
        &[json!(job_id), json!(random_uuid()), json!(1)],
    )
    .await?;
    assert_eq!(receipt["status"], "confirmed");
    receipt["claim_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| QaError::new("missing claim_id"))
}

async fn job_versions(db: &TestDatabase, run: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "select jsonb_object_agg(id,lifecycle_version)\n    from public.jobs where course_run_id={}",
        q(run)
    ))
    .await
}

async fn issuance_receipts(db: &TestDatabase, run: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select jsonb_build_array(to_jsonb(issuance),to_jsonb(request),to_jsonb(fee))\n    from private.course_run_job_requests issuance\n    join private.client_course_requests request on request.job_id=issuance.job_id\n    join private.job_commission_offers fee on fee.job_id=issuance.job_id\n    where issuance.course_run_id={}",
        q(run)
    ))
    .await
}

async fn original_claims(db: &TestDatabase, c1: &str, c2: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "select jsonb_agg(to_jsonb(claim) order by id)\n    from public.job_claims claim where id in ({},{})",
        q(c1),
        q(c2)
    ))
    .await
}

async fn schedule(db: &TestDatabase, run: &str) -> Result<Vec<Value>, QaError> {
    let val = db
        .sql_json(&format!(
            "select jsonb_agg(jsonb_build_object('id',session.id,'starts_at',session.starts_at,'ends_at',session.ends_at,\n    'offer_ids',(select jsonb_agg(offer.id order by offer.id) from public.job_sessions offer where offer.course_session_id=session.id))\n    order by session.starts_at,session.id)\n    from public.course_sessions session where session.course_run_id={}",
            q(run)
        ))
        .await?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("expected schedule array"))
}

async fn allocations(db: &TestDatabase, c1: &str, c2: &str) -> Result<Vec<Value>, QaError> {
    let val = db
        .sql_json(&format!(
            "select jsonb_agg(to_jsonb(session) order by id) from public.assignment_sessions session\n    where claim_id in ({}, {}) and released_at is null",
            q(c1),
            q(c2)
        ))
        .await?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("expected allocations array"))
}

async fn draft(
    db: &TestDatabase,
    who: &str,
    claim: &str,
    changes: Value,
) -> Result<String, QaError> {
    let res = rpc(
        db,
        who,
        "save_assignment_change",
        &[
            json!(null),
            json!(claim),
            json!({ "reason": "Fictional shared schedule request", "changes": changes }),
            json!(0),
            json!(random_uuid()),
        ],
    )
    .await?;
    res.as_str()
        .map(str::to_owned)
        .ok_or_else(|| QaError::new("expected draft change uuid"))
}

async fn read(db: &TestDatabase, id: &str, who: &str) -> Result<Value, QaError> {
    let arr = rpc(db, who, "assignment_changes", &[json!(id)]).await?;
    arr.get(0)
        .cloned()
        .ok_or_else(|| QaError::new("missing assignment_changes[0]"))
}

#[allow(clippy::too_many_arguments)]
async fn act(
    db: &TestDatabase,
    manager: &str,
    who: &str,
    id: &str,
    action: &str,
    note: &str,
    key: &str,
    version: Option<i64>,
) -> Result<Value, QaError> {
    let effective_version = match version {
        Some(v) => v,
        None => read(db, id, manager).await?["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?,
    };
    rpc(
        db,
        who,
        "assignment_change_action",
        &[
            json!(id),
            json!(action),
            json!(effective_version),
            json!(note),
            json!(key),
        ],
    )
    .await
}

async fn sibling_of(db: &TestDatabase, root: &str, c2: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select id from private.assignment_change_requests\n    where shared_schedule_group_id={} and claim_id={}",
        q(root),
        q(c2)
    ))
    .await
}

async fn approve(
    db: &TestDatabase,
    manager: &str,
    first: &str,
    second: &str,
    root: &str,
    sibling: &str,
) -> Result<(), QaError> {
    act(
        db,
        manager,
        manager,
        root,
        "accept",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    act(db, manager, first, root, "accept", "", &random_uuid(), None).await?;
    act(
        db,
        manager,
        manager,
        sibling,
        "accept",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    act(
        db,
        manager,
        second,
        sibling,
        "accept",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    Ok(())
}

async fn schedule_notice(db: &TestDatabase, learner: &str) -> Result<Option<Value>, QaError> {
    let inbox = rpc(
        db,
        learner,
        "notification_inbox",
        &[json!(false), json!(null), json!(null), json!(20)],
    )
    .await?;
    let items = inbox["items"]
        .as_array()
        .ok_or_else(|| QaError::new("expected inbox items array"))?;
    Ok(items
        .iter()
        .find(|item| item["kind"].as_str() == Some("course_schedule_changed"))
        .cloned())
}

async fn pin_attendance(
    db: &TestDatabase,
    learner: &str,
    manager: &str,
    slot_id: &str,
) -> Result<String, QaError> {
    db.sql(&format!(
        "insert into private.course_attendance_audit(session_id,user_id,actor_id,new_state,reason)
      values({},{},{},'{{\"state\":\"absent\"}}','Fictional retained evidence')
      returning id",
        q(slot_id),
        q(learner),
        q(manager),
    ))
    .await
}

#[tokio::test]
async fn db_shared_schedule_amendments() {
    if !qa::require_portal_test_mode("db_shared_schedule_amendments") {
        return;
    }

    with_default_test_database("shared_schedule_amendments", |db| async move {
        let across_midnight = json!([
            { "starts_at": "2045-01-01T12:00:00Z", "ends_at": "2045-01-01T15:00:00Z" }
        ]);
        let ends_at_midnight = json!([
            { "starts_at": "2045-01-01T12:00:00Z", "ends_at": "2045-01-01T14:00:00Z" }
        ]);
        for (sessions, unit, quantity) in [
            (&across_midnight, "per_day", 2_i64),
            (&ends_at_midnight, "per_day", 1_i64),
            (&across_midnight, "per_hour", 10_800_i64),
            (&ends_at_midnight, "per_teaching_unit", 7_200_i64),
            (&across_midnight, "fixed_total", 0_i64),
        ] {
            let actual = db
                .sql(&format!(
                    "select private.shared_schedule_quantity(\n      {}, 'Australia/Brisbane', {})",
                    q(&sessions.to_string()),
                    q(unit)
                ))
                .await?;
            let actual = actual
                .parse::<i64>()
                .or_else(|_| {
                    actual
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && v.fract() == 0.0)
                        .map(|v| v as i64)
                        .ok_or(())
                })
                .map_err(|_| QaError::new(format!("expected integer quantity: {actual}")))?;
            assert_eq!(actual, quantity);
        }
        println!(
            "PASS billable days follow the course zone and duration follows actual elapsed time"
        );
        verify_schedule(&db, false, true).await?;
        Ok(())
    })
    .await
    .expect("db_shared_schedule_amendments failed");
}

#[tokio::test]
async fn db_historical_shared_schedule() {
    if !qa::require_portal_test_mode("db_historical_shared_schedule") {
        return;
    }

    with_test_database(
        "historical_shared_schedule",
        TestDatabaseOptions::migrations_through("20261207084557"),
        |db| async move {
            verify_schedule(&db, true, false).await?;
            Ok(())
        },
    )
    .await
    .expect("db_historical_shared_schedule failed");
}

struct CourseOfferReceipt {
    offer: String,
    payload: Value,
    issue_key: String,
}

async fn verify_schedule(
    db: &TestDatabase,
    positions_in_one_offer: bool,
    standard_schedule_notice: bool,
) -> Result<(), QaError> {
    let manager = random_uuid();
    let first = random_uuid();
    let second = random_uuid();
    let learner = random_uuid();
    let outsider = random_uuid();
    let company = random_uuid();
    let template = random_uuid();
    let run = random_uuid();
    let customer = random_uuid();
    let customer_peer = random_uuid();
    let foreign_customer = random_uuid();
    let foreign_company = random_uuid();
    let operations = random_uuid();

    let accounts = [
        (&manager, "admin"),
        (&first, "lecturer"),
        (&second, "lecturer"),
        (&learner, "participant"),
        (&outsider, "lecturer"),
        (&customer, "client"),
        (&customer_peer, "client"),
        (&foreign_customer, "client"),
        (&operations, "management"),
    ];
    let users_values = accounts
        .iter()
        .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
        .collect::<Vec<_>>()
        .join(",");
    let roles_values = accounts
        .iter()
        .map(|(id, role)| format!("({},{})", q(id), q(role)))
        .collect::<Vec<_>>()
        .join(",");

    db.sql(&format!(
        "insert into auth.users(id,email,email_confirmed_at) values
      {users_values};
    insert into public.user_roles(user_id,role) values
      {roles_values};
    insert into public.organisations(id,name) values({},'Fictional course organisation'),
      ({},'Fictional different organisation');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values({},{}),({},{}),
      ({},{});
    insert into public.course_templates(id,title) values({},'Fictional shared workshop');
    insert into public.course_runs(id,organisation_id,template_id,time_zone,published)
      values({},{},{},'Australia/Brisbane',true);
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      select {}, local_midnight + days * interval '1 day' + interval '9 hours',
        local_midnight + days * interval '1 day' + interval '10 hours'
      from (select date_trunc('day', now() at time zone 'Australia/Brisbane') at time zone 'Australia/Brisbane' local_midnight) today
      cross join (values (10), (11)) scheduled(days);",
        q(&company),
        q(&foreign_company),
        q(&customer),
        q(&company),
        q(&customer_peer),
        q(&company),
        q(&foreign_customer),
        q(&foreign_company),
        q(&template),
        q(&run),
        q(&company),
        q(&template),
        q(&run),
    ))
    .await?;

    takeover_lecturer_fixtures(db, &[&first, &second], true).await?;

    rpc(
        db,
        &manager,
        "set_company_premium",
        &[json!(company), json!(true), json!(0), json!(random_uuid())],
    )
    .await?;
    let user_id = db
        .sql(&format!(
            "select luminovia_user_id from public.profiles where id={}",
            q(&learner)
        ))
        .await?;
    rpc(
        db,
        &manager,
        "request_company_participant_link",
        &[json!(company), json!(user_id), json!(random_uuid())],
    )
    .await?;
    rpc(
        db,
        &learner,
        "accept_company_participant_invitation",
        &[json!(company), json!(1), json!(random_uuid())],
    )
    .await?;
    db.actor(
        &manager,
        &format!(
            "select public.manage_course_enrolment({},{},'enrolled')",
            q(&run),
            q(&learner)
        ),
    )
    .await?;

    let first_claim: String;
    let mut second_claim = String::new();
    let mut course_offer_receipt: Option<CourseOfferReceipt> = None;

    if positions_in_one_offer {
        let defaults = rpc(db, &manager, "course_run_job_defaults", &[json!(run)]).await?;
        let first_start = defaults["sessions"][0]["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing default session starts_at"))?;
        let claim_deadline = format_utc_millis(parse_ts_ms(first_start)? - DAY_MS)?;
        let payload = json!({
            "source_revision": defaults["source_revision"],
            "gross_amount": 300,
            "gross_total_amount": 300,
            "currency": "AUD",
            "rate_unit": "fixed_total",
            "status": "published",
            "terms": "Retained fictional capacity terms",
            "requires_contract": false,
            "capacity": 2,
            "claim_deadline": claim_deadline,
        });
        for capacity in [json!(0), json!(21), json!(1.5), json!("2"), json!(null)] {
            let mut bad_payload = payload.clone();
            bad_payload["capacity"] = capacity;
            let err = rpc(
                db,
                &manager,
                "create_course_run_job",
                &[json!(run), bad_payload, json!(null), json!(random_uuid())],
            )
            .await
            .expect_err("expected 1 to 20 positions error");
            assert!(err.matches("1 to 20 positions"), "{err}");
        }
        let issue_key = random_uuid();
        let offer = rpc(
            db,
            &manager,
            "create_course_run_job",
            &[json!(run), payload.clone(), json!(null), json!(issue_key)],
        )
        .await?
        .as_str()
        .ok_or_else(|| QaError::new("missing offer id"))?
        .to_owned();
        assert_eq!(
            db.sql(&format!(
                "select capacity || ':' || capacity_basis from public.jobs where id={}",
                q(&offer)
            ))
            .await?,
            "2:per_position"
        );
        let first_detail = rpc(db, &first, "job_detail", &[json!(offer)]).await?;
        let first_receipt = rpc(
            db,
            &first,
            "claim_job",
            &[
                json!(offer),
                json!(random_uuid()),
                first_detail["terms_version"].clone(),
            ],
        )
        .await?;
        assert_eq!(first_receipt["status"], "confirmed");
        first_claim = first_receipt["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing first claim_id"))?
            .to_owned();
        course_offer_receipt = Some(CourseOfferReceipt {
            offer,
            payload,
            issue_key,
        });
    } else {
        first_claim =
            create_and_claim_job(db, &run, &manager, &first, 150, "AUD", "per_day").await?;
        second_claim =
            create_and_claim_job(db, &run, &manager, &second, 120, "EUR", "fixed_total").await?;
    }

    let initial_issuance_receipts = issuance_receipts(db, &run).await?;

    if let Some(ref receipt) = course_offer_receipt {
        let offer = &receipt.offer;
        let before_partial = schedule(db, &run).await?;
        let err = draft(
            db,
            &manager,
            &first_claim,
            json!({ "sessions": move_sessions(&before_partial, -2.0)? }),
        )
        .await
        .expect_err("expected open claim deadline error");
        assert!(err.matches("open claim deadline"), "{err}");

        let old_quote =
            rpc(db, &second, "job_detail", &[json!(offer)]).await?["terms_version"].clone();
        let partial = draft(
            db,
            &manager,
            &first_claim,
            json!({ "sessions": move_sessions(&before_partial, 1.0)? }),
        )
        .await?;
        act(
            db,
            &manager,
            &manager,
            &partial,
            "submit",
            "",
            &random_uuid(),
            None,
        )
        .await?;
        assert_eq!(
            read(db, &partial, &manager).await?["shared_schedule"]["required"],
            1
        );
        act(
            db,
            &manager,
            &manager,
            &partial,
            "accept",
            "",
            &random_uuid(),
            None,
        )
        .await?;
        act(
            db,
            &manager,
            &first,
            &partial,
            "accept",
            "",
            &random_uuid(),
            None,
        )
        .await?;
        act(
            db,
            &manager,
            &manager,
            &partial,
            "apply",
            "",
            &random_uuid(),
            None,
        )
        .await?;
        assert_eq!(
            read(db, &partial, &manager).await?["shared_schedule"]["state"],
            "applied"
        );
        let stale_quote = rpc(
            db,
            &second,
            "claim_job",
            &[json!(offer), json!(random_uuid()), old_quote],
        )
        .await?;
        assert_eq!(stale_quote["status"], "terms_changed");

        let after_partial = schedule(db, &run).await?;
        let stale_proposal = draft(
            db,
            &manager,
            &first_claim,
            json!({ "sessions": move_sessions(&after_partial, 1.0)? }),
        )
        .await?;
        act(
            db,
            &manager,
            &manager,
            &stale_proposal,
            "submit",
            "",
            &random_uuid(),
            None,
        )
        .await?;
        act(
            db,
            &manager,
            &manager,
            &stale_proposal,
            "accept",
            "",
            &random_uuid(),
            None,
        )
        .await?;
        act(
            db,
            &manager,
            &first,
            &stale_proposal,
            "accept",
            "",
            &random_uuid(),
            None,
        )
        .await?;

        let second_detail = rpc(db, &second, "job_detail", &[json!(offer)]).await?;
        let second_receipt = rpc(
            db,
            &second,
            "claim_job",
            &[
                json!(offer),
                json!(random_uuid()),
                second_detail["terms_version"].clone(),
            ],
        )
        .await?;
        assert_eq!(second_receipt["status"], "confirmed");
        second_claim = second_receipt["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing second claim_id"))?
            .to_owned();

        let blocked = read(db, &stale_proposal, &manager).await?;
        assert_eq!(blocked["shared_schedule"]["state"], "blocked");
        assert_eq!(blocked["can_apply"], false);
        let err = act(
            db,
            &manager,
            &manager,
            &stale_proposal,
            "apply",
            "",
            &random_uuid(),
            None,
        )
        .await
        .expect_err("expected linked offers changed error");
        assert!(err.matches("linked offers changed"), "{err}");
        assert_json_eq(
            &Value::Array(schedule(db, &run).await?),
            &Value::Array(after_partial),
        );
        act(
            db,
            &manager,
            &manager,
            &stale_proposal,
            "withdraw",
            "Fictional newly staffed position",
            &random_uuid(),
            None,
        )
        .await?;
        println!(
            "PASS a partially staffed move refreshes outstanding quotes and a new claim invalidates prior consent"
        );
    }

    let initial_job_versions = job_versions(db, &run).await?;
    let base = schedule(db, &run).await?;
    let original_allocations = allocations(db, &first_claim, &second_claim).await?;
    let retained = original_claims(db, &first_claim, &second_claim).await?;
    let requested = move_sessions(&base, 1.0)?;

    let options = rpc(db, &manager, "changeable_assignments", &[]).await?;
    let options_arr = options
        .as_array()
        .ok_or_else(|| QaError::new("expected options array"))?;
    let first_option = options_arr
        .iter()
        .find(|item| item["claim_id"].as_str() == Some(first_claim.as_str()))
        .ok_or_else(|| QaError::new("missing firstClaim option"))?;
    assert_eq!(first_option["shared_schedule_only"], true);
    let second_option = options_arr
        .iter()
        .find(|item| item["claim_id"].as_str() == Some(second_claim.as_str()))
        .ok_or_else(|| QaError::new("missing secondClaim option"))?;
    assert_eq!(second_option["schedule_editable"], true);

    let first_options = rpc(db, &first, "changeable_assignments", &[]).await?;
    assert!(
        !first_options
            .as_array()
            .ok_or_else(|| QaError::new("expected first options array"))?
            .iter()
            .any(|item| item["claim_id"].as_str() == Some(first_claim.as_str()))
    );

    let err = draft(db, &first, &first_claim, json!({ "sessions": requested }))
        .await
        .expect_err("expected draft denial for lecturer");
    let expected_code = if positions_in_one_offer {
        "42501"
    } else {
        "22023"
    };
    assert!(err.matches(expected_code), "{err}");

    let err = draft(
        db,
        &manager,
        &first_claim,
        json!({
            "sessions": requested,
            "location": "https://example.invalid/different-shared-venue",
        }),
    )
    .await
    .expect_err("expected original course scope error");
    assert!(err.matches("original course scope"), "{err}");

    let err = draft(db, &manager, &first_claim, json!({ "sessions": [] }))
        .await
        .expect_err("expected Invalid assignment change error");
    assert!(err.matches("Invalid assignment change"), "{err}");

    if !positions_in_one_offer {
        let err = draft(
            db,
            &manager,
            &first_claim,
            json!({ "sessions": &requested[..1] }),
        )
        .await
        .expect_err("expected agreed billable quantity error");
        assert!(err.matches("agreed billable quantity"), "{err}");
    }

    let err = draft(
        db,
        &manager,
        &first_claim,
        json!({ "sessions": move_sessions(&base, -1.0)? }),
    )
    .await
    .expect_err("expected withdrawal deadline error");
    assert!(err.matches("withdrawal deadline"), "{err}");

    let customer_options = rpc(db, &customer, "changeable_assignments", &[]).await?;
    let customer_choice = customer_options
        .as_array()
        .ok_or_else(|| QaError::new("expected customer options array"))?
        .iter()
        .find(|item| item["claim_id"].as_str() == Some(first_claim.as_str()))
        .ok_or_else(|| QaError::new("missing customer choice"))?;
    assert_eq!(customer_choice["shared_schedule_only"], true);
    assert_eq!(customer_choice["current"]["amount"], Value::Null);
    assert_eq!(customer_choice["current"]["terms"], Value::Null);

    let foreign_options = rpc(db, &foreign_customer, "changeable_assignments", &[]).await?;
    assert!(
        !foreign_options
            .as_array()
            .ok_or_else(|| QaError::new("expected foreign customer options"))?
            .iter()
            .any(|item| item["claim_id"].as_str() == Some(first_claim.as_str()))
    );

    for changes in [
        json!({ "sessions": requested, "terms": "Forbidden private terms" }),
        json!({ "sessions": requested, "amount": 42 }),
        json!({ "sessions": requested, "location": "https://example.invalid/different-venue" }),
    ] {
        let err = draft(db, &customer, &first_claim, changes)
            .await
            .expect_err("expected 42501 for customer forbidden field");
        assert!(err.matches("42501"), "{err}");
    }

    let err = draft(
        db,
        &foreign_customer,
        &first_claim,
        json!({ "sessions": requested }),
    )
    .await
    .expect_err("expected 42501 for foreign customer");
    assert!(err.matches("42501"), "{err}");

    let rejected = draft(
        db,
        &customer,
        &first_claim,
        json!({ "sessions": requested }),
    )
    .await?;
    let err = read(db, &rejected, &manager)
        .await
        .expect_err("expected 42501 reading customer draft before submit");
    assert!(err.matches("42501"), "{err}");

    let submit_key = random_uuid();
    assert_eq!(
        act(
            db,
            &manager,
            &customer,
            &rejected,
            "submit",
            "",
            &submit_key,
            Some(1)
        )
        .await?,
        json!(rejected)
    );
    assert_eq!(
        act(
            db,
            &manager,
            &customer,
            &rejected,
            "submit",
            "",
            &submit_key,
            Some(1)
        )
        .await?,
        json!(rejected)
    );
    assert_eq!(
        read(db, &rejected, &customer).await?["awaiting_coordination"],
        true
    );
    assert_eq!(read(db, &rejected, &manager).await?["can_coordinate"], true);
    assert_eq!(read(db, &rejected, &manager).await?["can_respond"], false);
    assert_eq!(
        read(db, &rejected, &manager).await?["shared_schedule"],
        Value::Null
    );
    assert_eq!(sibling_of(db, &rejected, &second_claim).await?, "");

    for actor_id in [&first, &customer_peer] {
        let err = read(db, &rejected, actor_id)
            .await
            .expect_err("expected 42501 reading uncoordinated request");
        assert!(err.matches("42501"), "{err}");
    }
    let err = act(
        db,
        &manager,
        &customer,
        &rejected,
        "coordinate",
        "",
        &random_uuid(),
        None,
    )
    .await
    .expect_err("expected 42501 on customer coordinate");
    assert!(err.matches("42501"), "{err}");
    let err = act(
        db,
        &manager,
        &manager,
        &rejected,
        "accept",
        "",
        &random_uuid(),
        None,
    )
    .await
    .expect_err("expected first coordinate error");
    assert!(err.matches("first coordinate"), "{err}");

    let coordinate_key = random_uuid();
    assert_eq!(
        act(
            db,
            &manager,
            &manager,
            &rejected,
            "coordinate",
            "",
            &coordinate_key,
            Some(2)
        )
        .await?,
        json!(rejected)
    );
    assert_eq!(
        act(
            db,
            &manager,
            &manager,
            &rejected,
            "coordinate",
            "",
            &coordinate_key,
            Some(2)
        )
        .await?,
        json!(rejected)
    );
    assert_eq!(
        read(db, &rejected, &customer).await?["awaiting_coordination"],
        false
    );

    let rejected_sibling = sibling_of(db, &rejected, &second_claim).await?;
    assert_eq!(rejected_sibling.len(), 36);
    assert!(
        rejected_sibling
            .bytes()
            .all(|b| matches!(b, b'a'..=b'f' | b'0'..=b'9' | b'-')),
        "unexpected uuid: {rejected_sibling}"
    );
    let err = read(db, &rejected_sibling, &first)
        .await
        .expect_err("expected 42501 reading sibling");
    assert!(err.matches("42501"), "{err}");
    let err = read(db, &rejected, &outsider)
        .await
        .expect_err("expected 42501 for outsider");
    assert!(err.matches("42501"), "{err}");

    let waiting = read(db, &rejected, &first).await?["shared_schedule"].clone();
    assert_json_eq(
        &waiting,
        &json!({
            "required": 2,
            "accepted": 0,
            "state": "awaiting_consent",
        }),
    );

    let duplicate = draft(
        db,
        &manager,
        &second_claim,
        json!({ "sessions": requested }),
    )
    .await?;
    let err = act(
        db,
        &manager,
        &manager,
        &duplicate,
        "submit",
        "",
        &random_uuid(),
        None,
    )
    .await
    .expect_err("expected already open for this course error");
    assert!(err.matches("already open for this course"), "{err}");

    act(
        db,
        &manager,
        &second,
        &rejected_sibling,
        "reject",
        "Fictional lecturer could not attend.",
        &random_uuid(),
        None,
    )
    .await?;
    assert_eq!(
        read(db, &rejected, &first).await?["shared_schedule"]["state"],
        "blocked"
    );
    let err = act(
        db,
        &manager,
        &first,
        &rejected,
        "accept",
        "",
        &random_uuid(),
        None,
    )
    .await
    .expect_err("expected no longer awaits consent error");
    assert!(err.matches("no longer awaits consent"), "{err}");
    assert_json_eq(
        &Value::Array(schedule(db, &run).await?),
        &Value::Array(base.clone()),
    );
    println!(
        "PASS shared scope, retained withdrawal deadline, single proposal and scoped individual rejection"
    );

    let before_effective = read(db, &rejected, &manager).await?["original"].clone();
    let next_amount = add_num(&before_effective["amount"], 1)?;
    let mut next_total_amount = add_num(&before_effective["total_amount"], 2)?;
    if before_effective["rate_unit"] == "fixed_total" {
        next_total_amount = next_amount.clone();
    }
    let private_terms = "Fictional assignment-specific addendum";
    let individual_change = json!({
        "sessions": requested,
        "terms": private_terms,
        "amount": next_amount,
        "total_amount": next_total_amount,
    });
    if !positions_in_one_offer {
        let err = draft(db, &manager, &first_claim, individual_change.clone())
            .await
            .expect_err("expected 22023 on non-position offer individual change");
        assert!(err.matches("22023"), "{err}");
    }
    let root = draft(
        db,
        &manager,
        &first_claim,
        if positions_in_one_offer {
            individual_change.clone()
        } else {
            json!({ "sessions": requested })
        },
    )
    .await?;
    act(
        db,
        &manager,
        &manager,
        &root,
        "submit",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    let sibling = sibling_of(db, &root, &second_claim).await?;
    assert_eq!(
        read(db, &root, &first).await?["proposed"]["terms"],
        if positions_in_one_offer {
            json!(private_terms)
        } else {
            before_effective["terms"].clone()
        }
    );
    assert_ne!(
        read(db, &sibling, &second).await?["proposed"]["terms"],
        json!(private_terms)
    );
    let err = read(db, &root, &second)
        .await
        .expect_err("expected 42501 for second reading root");
    assert!(err.matches("42501"), "{err}");
    let err = read(db, &root, &customer)
        .await
        .expect_err("expected 42501 for customer reading root");
    assert!(err.matches("42501"), "{err}");

    if positions_in_one_offer {
        let err = act(
            db,
            &manager,
            &operations,
            &root,
            "accept",
            "",
            &random_uuid(),
            None,
        )
        .await
        .expect_err("expected finance authority error");
        assert!(err.matches("finance authority"), "{err}");
    }
    act(
        db,
        &manager,
        &manager,
        &root,
        "accept",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    act(
        db,
        &manager,
        &first,
        &root,
        "accept",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    assert_eq!(read(db, &root, &manager).await?["can_apply"], false);
    let err = act(
        db,
        &manager,
        &manager,
        &root,
        "apply",
        "",
        &random_uuid(),
        None,
    )
    .await
    .expect_err("expected requires consent to the same shared schedule");
    assert!(
        err.matches("requires consent to the same shared schedule"),
        "{err}"
    );
    assert_json_eq(
        &Value::Array(schedule(db, &run).await?),
        &Value::Array(base.clone()),
    );

    act(
        db,
        &manager,
        &manager,
        &sibling,
        "accept",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    act(
        db,
        &manager,
        &second,
        &sibling,
        "accept",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    assert_json_eq(
        &read(db, &sibling, &second).await?["shared_schedule"],
        &json!({
            "required": 2,
            "accepted": 2,
            "state": "ready",
        }),
    );
    let err = act(
        db,
        &manager,
        &second,
        &sibling,
        "apply",
        "",
        &random_uuid(),
        None,
    )
    .await
    .expect_err("expected 42501 on lecturer apply");
    assert!(err.matches("42501"), "{err}");
    if positions_in_one_offer {
        assert_eq!(read(db, &sibling, &operations).await?["can_apply"], false);
        let err = act(
            db,
            &manager,
            &operations,
            &sibling,
            "apply",
            "",
            &random_uuid(),
            None,
        )
        .await
        .expect_err("expected Current finance authority error");
        assert!(err.matches("Current finance authority"), "{err}");
    }

    let private_commitment = random_uuid();
    let req1_start = requested[1]["starts_at"]
        .as_str()
        .ok_or_else(|| QaError::new("missing requested[1].starts_at"))?;
    let req1_end = requested[1]["ends_at"]
        .as_str()
        .ok_or_else(|| QaError::new("missing requested[1].ends_at"))?;
    db.sql(&format!(
        "insert into public.personal_events(id,user_id,title,starts_at,ends_at,time_zone)
    values({},{},'Fictional private calendar block',
      {},{},'Europe/Berlin')",
        q(&private_commitment),
        q(&second),
        q(req1_start),
        q(req1_end),
    ))
    .await?;

    let err = act(
        db,
        &manager,
        &manager,
        &root,
        "apply",
        "",
        &random_uuid(),
        None,
    )
    .await
    .expect_err("expected conflict with current commitments");
    assert!(err.matches("conflict with current commitments"), "{err}");
    assert_json_eq(
        &Value::Array(schedule(db, &run).await?),
        &Value::Array(base.clone()),
    );
    assert_eq!(
        db.sql(&format!(
            "select count(*) from private.assignment_amendments where change_id in ({},{})",
            q(&root),
            q(&sibling)
        ))
        .await?,
        "0"
    );
    db.sql(&format!(
        "delete from public.personal_events where id={}",
        q(&private_commitment)
    ))
    .await?;

    let apply_key = random_uuid();
    let sibling_apply_key = random_uuid();
    let root_version = read(db, &root, &manager).await?["version"]
        .as_i64()
        .ok_or_else(|| QaError::new("missing root version"))?;
    let sibling_version = read(db, &sibling, &manager).await?["version"]
        .as_i64()
        .ok_or_else(|| QaError::new("missing sibling version"))?;
    let (app0, app1) = tokio::join!(
        act(
            db,
            &manager,
            &manager,
            &root,
            "apply",
            "",
            &apply_key,
            Some(root_version)
        ),
        act(
            db,
            &manager,
            &manager,
            &sibling,
            "apply",
            "",
            &sibling_apply_key,
            Some(sibling_version)
        ),
    );
    match (&app0, &app1) {
        (Ok(_), Err(err)) => {
            assert!(err.matches("40001") || err.matches("PT409"), "{err}");
            assert_eq!(
                act(
                    db,
                    &manager,
                    &manager,
                    &root,
                    "apply",
                    "",
                    &apply_key,
                    Some(root_version)
                )
                .await?,
                json!(root)
            );
        }
        (Err(err), Ok(_)) => {
            assert!(err.matches("40001") || err.matches("PT409"), "{err}");
        }
        _ => {
            return Err(QaError::new(format!(
                "expected 1 fulfilled and 1 rejected apply: app0={app0:?}, app1={app1:?}"
            )));
        }
    }

    assert_json_eq(
        &read(db, &root, &manager).await?["shared_schedule"],
        &json!({
            "required": 2,
            "accepted": 2,
            "state": "applied",
        }),
    );
    assert_eq!(read(db, &sibling, &second).await?["status"], "applied");

    let moved = schedule(db, &run).await?;
    let moved_ids = moved
        .iter()
        .map(|row| (row["id"].clone(), row["offer_ids"].clone()))
        .collect::<Vec<_>>();
    let base_ids = base
        .iter()
        .map(|row| (row["id"].clone(), row["offer_ids"].clone()))
        .collect::<Vec<_>>();
    assert_eq!(moved_ids, base_ids);

    let moved_times = moved
        .iter()
        .map(|row| {
            Ok((
                parse_ts_ms(row["starts_at"].as_str().unwrap_or_default())?,
                parse_ts_ms(row["ends_at"].as_str().unwrap_or_default())?,
            ))
        })
        .collect::<Result<Vec<_>, QaError>>()?;
    let requested_times = requested
        .iter()
        .map(|row| {
            Ok((
                parse_ts_ms(row["starts_at"].as_str().unwrap_or_default())?,
                parse_ts_ms(row["ends_at"].as_str().unwrap_or_default())?,
            ))
        })
        .collect::<Result<Vec<_>, QaError>>()?;
    assert_eq!(moved_times, requested_times);

    assert_eq!(
        db.sql(&format!(
            "select count(*) from private.assignment_session_supersessions superseded
    join public.assignment_sessions session on session.id=superseded.session_id
    join private.assignment_amendments amendment on amendment.id=superseded.amendment_id
    where amendment.change_id in ({},{}) and session.released_at is not null",
            q(&root),
            q(&sibling)
        ))
        .await?,
        "2"
    );

    let mut unchanged_allocations = Vec::new();
    for alloc in &original_allocations {
        let s = parse_ts_ms(alloc["starts_at"].as_str().unwrap_or_default())?;
        let e = parse_ts_ms(alloc["ends_at"].as_str().unwrap_or_default())?;
        if requested_times.iter().any(|(rs, re)| *rs == s && *re == e) {
            unchanged_allocations.push(alloc.clone());
        }
    }
    assert_eq!(unchanged_allocations.len(), 2);
    let current_allocations = allocations(db, &first_claim, &second_claim).await?;
    let retained_unchanged = current_allocations
        .iter()
        .filter(|alloc| unchanged_allocations.iter().any(|u| u["id"] == alloc["id"]))
        .cloned()
        .collect::<Vec<_>>();
    assert_json_eq(
        &Value::Array(retained_unchanged),
        &Value::Array(unchanged_allocations),
    );
    assert_json_eq(
        &original_claims(db, &first_claim, &second_claim).await?,
        &retained,
    );

    let effective = db
        .sql_json(&format!(
            "select private.effective_assignment({})",
            q(&first_claim)
        ))
        .await?;
    assert_eq!(
        effective["terms"],
        if positions_in_one_offer {
            json!(private_terms)
        } else {
            before_effective["terms"].clone()
        }
    );
    assert_eq!(
        json_f64(&effective["amount"])?,
        json_f64(if positions_in_one_offer {
            &next_amount
        } else {
            &before_effective["amount"]
        })?
    );
    assert_eq!(
        json_f64(&effective["total_amount"])?,
        json_f64(if positions_in_one_offer {
            &next_total_amount
        } else {
            &before_effective["total_amount"]
        })?
    );
    let sibling_effective = db
        .sql_json(&format!(
            "select private.effective_assignment({})",
            q(&second_claim)
        ))
        .await?;
    assert_ne!(sibling_effective["terms"], json!(private_terms));

    if positions_in_one_offer {
        let entry = db
            .sql_json(&format!(
                "select to_jsonb(amendment) from private.assignment_financial_amendments amendment
      where claim_id={}",
                q(&first_claim)
            ))
            .await?;
        assert_eq!(json_f64(&entry["gross_total_amount"])?, 300.0);
        let next_total_f64 = json_f64(&next_total_amount)?;
        assert_eq!(
            json_f64(&entry["lecturer_net_total_amount"])?,
            next_total_f64
        );
        assert_eq!(
            json_f64(&entry["platform_total_amount"])?,
            300.0 - next_total_f64
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.assignment_financial_amendments where claim_id={}",
                q(&second_claim)
            ))
            .await?,
            "0"
        );
    }

    let expected_versions = initial_job_versions
        .as_object()
        .ok_or_else(|| QaError::new("expected initial_job_versions object"))?
        .iter()
        .map(|(k, v)| {
            let ver = v
                .as_i64()
                .ok_or_else(|| QaError::new("expected version integer"))?;
            Ok((k.clone(), json!(ver + 1)))
        })
        .collect::<Result<serde_json::Map<String, Value>, QaError>>()?;
    assert_json_eq(
        &job_versions(db, &run).await?,
        &Value::Object(expected_versions),
    );

    if let Some(ref receipt) = course_offer_receipt {
        assert!(!initial_issuance_receipts.is_empty());
        assert_eq!(
            issuance_receipts(db, &run).await?,
            initial_issuance_receipts
        );
        assert_eq!(
            rpc(
                db,
                &manager,
                "create_course_run_job",
                &[
                    json!(run),
                    receipt.payload.clone(),
                    json!(null),
                    json!(receipt.issue_key),
                ],
            )
            .await?,
            json!(receipt.offer)
        );
        println!(
            "PASS course-linked offer creation and idempotent issuance receipt after a two-position amendment"
        );
    }

    assert_eq!(
        db.sql(&format!(
            "select status from public.course_enrolments where course_run_id={} and user_id={}",
            q(&run),
            q(&learner)
        ))
        .await?,
        "enrolled"
    );
    let schedule_href = format!(
        "/courses/{run}/workspace{}",
        if standard_schedule_notice {
            "#course-schedule"
        } else {
            ""
        }
    );
    let premium_notice = schedule_notice(db, &learner).await?;
    assert_eq!(
        premium_notice
            .as_ref()
            .and_then(|n| n.get("href"))
            .and_then(|v| v.as_str()),
        Some(schedule_href.as_str())
    );
    println!(
        "PASS joint consent, calendar conflict rollback, concurrent apply, retained IDs, compensation and enrolment notice"
    );

    let pinned_slot = moved[1].clone();
    let pinned_slot_id = pinned_slot["id"]
        .as_str()
        .ok_or_else(|| QaError::new("missing pinned_slot id"))?
        .to_owned();
    let attendance_receipt = pin_attendance(db, &learner, &manager, &pinned_slot_id).await?;
    let old_allocations = allocations(db, &first_claim, &second_claim).await?;
    let mut added_sessions = move_sessions(&moved, 0.0)?;
    added_sessions.extend(move_sessions(&moved[moved.len() - 1..], 2.0 / 24.0)?);
    let added = draft(
        db,
        &manager,
        &first_claim,
        json!({ "sessions": added_sessions }),
    )
    .await?;
    act(
        db,
        &manager,
        &manager,
        &added,
        "submit",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    let added_sibling = sibling_of(db, &added, &second_claim).await?;
    approve(db, &manager, &first, &second, &added, &added_sibling).await?;
    act(
        db,
        &manager,
        &manager,
        &added,
        "apply",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    let expanded = schedule(db, &run).await?;
    assert_eq!(expanded.len(), 3);
    assert_json_eq(
        &Value::Array(expanded[..2].to_vec()),
        &Value::Array(moved.clone()),
    );
    assert_eq!(
        expanded[2]["offer_ids"].as_array().map(Vec::len),
        moved[0]["offer_ids"].as_array().map(Vec::len)
    );
    let added_allocations = allocations(db, &first_claim, &second_claim).await?;
    let retained_old_allocations = added_allocations
        .iter()
        .filter(|item| old_allocations.iter().any(|old| old["id"] == item["id"]))
        .cloned()
        .collect::<Vec<_>>();
    assert_json_eq(
        &Value::Array(retained_old_allocations),
        &Value::Array(old_allocations),
    );

    let retired_slot = if positions_in_one_offer {
        expanded[0].clone()
    } else {
        expanded[2].clone()
    };
    let retired_slot_id = retired_slot["id"]
        .as_str()
        .ok_or_else(|| QaError::new("missing retired_slot id"))?;
    let retired_slot_start = parse_ts_ms(
        retired_slot["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing retired_slot starts_at"))?,
    )?;
    let keep = expanded
        .iter()
        .filter(|row| row["id"] != retired_slot["id"])
        .cloned()
        .collect::<Vec<_>>();
    let remove = draft(
        db,
        &manager,
        &first_claim,
        json!({ "sessions": move_sessions(&keep, 0.0)? }),
    )
    .await?;
    act(
        db,
        &manager,
        &manager,
        &remove,
        "submit",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    let remove_sibling = sibling_of(db, &remove, &second_claim).await?;
    approve(db, &manager, &first, &second, &remove, &remove_sibling).await?;
    act(
        db,
        &manager,
        &manager,
        &remove,
        "apply",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    assert_json_eq(
        &Value::Array(schedule(db, &run).await?),
        &Value::Array(keep.clone()),
    );

    let retirement = db
        .sql_json(&format!(
            "select to_jsonb(receipt)\n    from private.shared_course_retired_sessions receipt where course_session_id={}",
            q(retired_slot_id)
        ))
        .await?;
    assert_eq!(retirement["group_id"], json!(remove));
    assert_eq!(retirement["course_session"]["id"], retired_slot["id"]);
    assert_eq!(
        parse_ts_ms(
            retirement["course_session"]["starts_at"]
                .as_str()
                .ok_or_else(|| QaError::new("missing retirement starts_at"))?
        )?,
        retired_slot_start
    );
    let retired_offer_ids = retirement["offer_sessions"]
        .as_array()
        .ok_or_else(|| QaError::new("missing retirement offer_sessions"))?
        .iter()
        .map(|s| s["id"].clone())
        .collect::<Vec<_>>();
    assert_eq!(Value::Array(retired_offer_ids), retired_slot["offer_ids"]);
    assert_eq!(
        db.sql(&format!(
            "select count(*) from public.assignment_sessions\n    where claim_id in ({}, {}) and released_at is null",
            q(&first_claim),
            q(&second_claim)
        ))
        .await?,
        "4"
    );
    let expected_remaining_allocs = added_allocations
        .into_iter()
        .filter(|item| {
            item["starts_at"].as_str().and_then(|s| parse_ts_ms(s).ok()) != Some(retired_slot_start)
        })
        .collect::<Vec<_>>();
    assert_json_eq(
        &Value::Array(allocations(db, &first_claim, &second_claim).await?),
        &Value::Array(expected_remaining_allocs),
    );
    assert_eq!(
        db.sql(&format!(
            "select session_id from private.course_attendance_audit where id={}",
            q(&attendance_receipt)
        ))
        .await?,
        pinned_slot_id
    );
    assert_json_eq(
        &original_claims(db, &first_claim, &second_claim).await?,
        &retained,
    );
    println!(
        "PASS add and remove sessions with retained identifiers, attendance, exact retirement receipts and contract values"
    );

    let unpinned_slot = keep
        .iter()
        .find(|row| row["id"] != pinned_slot["id"])
        .cloned()
        .ok_or_else(|| QaError::new("missing unpinned_slot"))?;
    let unpinned_slot_id = unpinned_slot["id"]
        .as_str()
        .ok_or_else(|| QaError::new("missing unpinned_slot id"))?
        .to_owned();
    let mut later_sessions = move_sessions(&[pinned_slot], 0.0)?;
    later_sessions.extend(move_sessions(&[unpinned_slot], 1.0 / 24.0)?);
    let later = draft(
        db,
        &manager,
        &first_claim,
        json!({ "sessions": later_sessions }),
    )
    .await?;
    act(
        db,
        &manager,
        &manager,
        &later,
        "submit",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    let later_sibling = sibling_of(db, &later, &second_claim).await?;
    approve(db, &manager, &first, &second, &later, &later_sibling).await?;
    pin_attendance(db, &learner, &manager, &unpinned_slot_id).await?;
    let err = act(
        db,
        &manager,
        &manager,
        &later,
        "apply",
        "",
        &random_uuid(),
        None,
    )
    .await
    .expect_err("expected changed session has retained attendance evidence");
    assert!(
        err.matches("changed session has retained attendance evidence"),
        "{err}"
    );
    assert_json_eq(
        &Value::Array(schedule(db, &run).await?),
        &Value::Array(keep.clone()),
    );

    // Advance the first slot into teaching history without changing its IDs.
    // Both exact attendance receipts already exist when the amendment is drafted.
    act(
        db,
        &manager,
        &manager,
        &later,
        "withdraw",
        "Fictional replacement of a blocked proposal.",
        &random_uuid(),
        None,
    )
    .await?;
    let first_slot = &keep[0];
    let first_slot_id = first_slot["id"]
        .as_str()
        .ok_or_else(|| QaError::new("missing first_slot id"))?;
    let first_slot_start = first_slot["starts_at"]
        .as_str()
        .ok_or_else(|| QaError::new("missing first_slot starts_at"))?;
    db.sql(&format!(
        "
    update public.course_sessions set starts_at=date_trunc('second',now())-interval '2 days',
        ends_at=date_trunc('second',now())-interval '2 days'+interval '1 hour'
      where id={};
    update public.job_sessions offer set starts_at=session.starts_at, ends_at=session.ends_at
      from public.course_sessions session where offer.course_session_id=session.id and session.id={};
    update public.assignment_sessions allocation set starts_at=session.starts_at, ends_at=session.ends_at
      from public.course_sessions session where session.id={}
        and allocation.claim_id in ({}, {})
        and allocation.released_at is null and allocation.starts_at={}::timestamptz;
  ",
        q(first_slot_id),
        q(first_slot_id),
        q(first_slot_id),
        q(&first_claim),
        q(&second_claim),
        q(first_slot_start),
    ))
    .await?;

    let teaching_history = schedule(db, &run).await?;
    let hist0_start_ms = parse_ts_ms(
        teaching_history[0]["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing teaching_history[0].starts_at"))?,
    )?;
    let hist0_end_ms = parse_ts_ms(
        teaching_history[0]["ends_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing teaching_history[0].ends_at"))?,
    )?;
    let historical_allocations = allocations(db, &first_claim, &second_claim)
        .await?
        .into_iter()
        .filter(|item| {
            item["starts_at"].as_str().and_then(|s| parse_ts_ms(s).ok()) == Some(hist0_start_ms)
        })
        .collect::<Vec<_>>();
    assert_eq!(historical_allocations.len(), 2);
    let historical_delivery = historical_allocations
        .iter()
        .find(|item| item["claim_id"].as_str() == Some(first_claim.as_str()))
        .cloned()
        .ok_or_else(|| QaError::new("missing historical_delivery"))?;
    let historical_delivery_id = historical_delivery["id"]
        .as_str()
        .ok_or_else(|| QaError::new("missing historical_delivery id"))?
        .to_owned();
    db.sql(&format!(
        "insert into private.delivery_records(session_id) values({});",
        q(&historical_delivery_id)
    ))
    .await?;

    let evidence = json!({
        "outcome": "completed",
        "actual_start": format_utc_millis(hist0_start_ms)?,
        "actual_end": format_utc_millis(hist0_end_ms)?,
        "time_zone": "Europe/Berlin",
        "notes": "Fictional completed delivery",
        "correction_reason": "",
    });
    rpc(
        db,
        &first,
        "save_delivery_draft",
        &[
            json!(historical_delivery_id),
            json!(0),
            evidence,
            json!(random_uuid()),
        ],
    )
    .await?;
    rpc(
        db,
        &first,
        "submit_delivery",
        &[
            json!(historical_delivery_id),
            json!(1),
            json!(random_uuid()),
        ],
    )
    .await?;
    let delivery_receipt = db
        .sql(&format!(
            "select latest_submission_id from private.delivery_records\n    where session_id={}",
            q(&historical_delivery_id)
        ))
        .await?;
    assert!(!delivery_receipt.is_empty());

    assert!(
        rpc(db, &manager, "changeable_assignments", &[])
            .await?
            .as_array()
            .ok_or_else(|| QaError::new("expected changeable_assignments array"))?
            .iter()
            .any(|item| item["claim_id"].as_str() == Some(first_claim.as_str()))
    );

    let mut future_sessions = move_sessions(&teaching_history, 0.0)?;
    future_sessions.extend(move_sessions(&teaching_history[1..], 2.0 / 24.0)?);

    let err = draft(
        db,
        &manager,
        &first_claim,
        json!({
            "sessions": future_sessions,
            "terms": "Forbidden retroactive fictional terms",
        }),
    )
    .await
    .expect_err("expected require future delivery or 22023");
    let expected_err = if positions_in_one_offer {
        "require future delivery"
    } else {
        "22023"
    };
    assert!(err.matches(expected_err), "{err}");

    let mut bad_missing_hist = move_sessions(&teaching_history[1..], 0.0)?;
    bad_missing_hist.extend(move_sessions(&teaching_history[1..], 2.0 / 24.0)?);
    let err = draft(
        db,
        &manager,
        &first_claim,
        json!({ "sessions": bad_missing_hist }),
    )
    .await
    .expect_err("expected PT409 or PT422");
    assert!(err.matches("PT409") || err.matches("PT422"), "{err}");

    let mut bad_moved_hist = move_sessions(&teaching_history[..1], -1.0)?;
    bad_moved_hist.extend(move_sessions(&teaching_history[1..], 0.0)?);
    let err = draft(
        db,
        &manager,
        &first_claim,
        json!({ "sessions": bad_moved_hist }),
    )
    .await
    .expect_err("expected 22023");
    assert!(err.matches("22023"), "{err}");

    let remainder = draft(
        db,
        &manager,
        &first_claim,
        json!({ "sessions": future_sessions }),
    )
    .await?;
    act(
        db,
        &manager,
        &manager,
        &remainder,
        "submit",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    let remainder_sibling = sibling_of(db, &remainder, &second_claim).await?;
    approve(
        db,
        &manager,
        &first,
        &second,
        &remainder,
        &remainder_sibling,
    )
    .await?;

    if standard_schedule_notice {
        let notice_id = premium_notice
            .as_ref()
            .and_then(|n| n.get("id"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| QaError::new("missing premium_notice.id"))?;
        db.actor(
            &learner,
            &format!(
                "select public.mark_notifications(array[{}]::uuid[],null,true)",
                q(notice_id)
            ),
        )
        .await?;
        let marked = schedule_notice(db, &learner).await?;
        assert!(
            marked
                .as_ref()
                .and_then(|n| n.get("read_at"))
                .is_some_and(|v| !v.is_null())
        );
    }

    act(
        db,
        &manager,
        &manager,
        &remainder,
        "apply",
        "",
        &random_uuid(),
        None,
    )
    .await?;
    let extended = schedule(db, &run).await?;
    assert_eq!(extended.len(), 3);
    assert_json_eq(
        &Value::Array(extended[..2].to_vec()),
        &Value::Array(teaching_history),
    );
    let current_allocs_after = allocations(db, &first_claim, &second_claim).await?;
    let retained_hist_allocs = current_allocs_after
        .iter()
        .filter(|item| historical_allocations.iter().any(|h| h["id"] == item["id"]))
        .cloned()
        .collect::<Vec<_>>();
    assert_json_eq(
        &Value::Array(retained_hist_allocs),
        &Value::Array(historical_allocations),
    );
    assert_json_eq(
        &original_claims(db, &first_claim, &second_claim).await?,
        &retained,
    );
    assert_eq!(
        db.sql(&format!(
            "select latest_submission_id from private.delivery_records\n    where session_id={}",
            q(&historical_delivery_id)
        ))
        .await?,
        delivery_receipt
    );
    println!(
        "PASS a started shared course can amend future sessions while retaining original allocations and attendance evidence"
    );

    if standard_schedule_notice {
        let updated = schedule_notice(db, &learner)
            .await?
            .ok_or_else(|| QaError::new("expected updated scheduleNotice"))?;
        let premium_id = premium_notice
            .as_ref()
            .and_then(|n| n.get("id"))
            .ok_or_else(|| QaError::new("missing premium_notice.id"))?;
        assert_eq!(&updated["id"], premium_id);
        assert_eq!(updated["href"], json!(schedule_href));
        assert_eq!(updated["read_at"], Value::Null);
        rpc(
            db,
            &manager,
            "set_company_premium",
            &[json!(company), json!(false), json!(1), json!(random_uuid())],
        )
        .await?;
        assert_json_eq(
            &schedule_notice(db, &learner)
                .await?
                .ok_or_else(|| QaError::new("expected notice after downgrade"))?,
            &updated,
        );
        let workspace = rpc(db, &learner, "course_workspace", &[json!(run)]).await?;
        assert_eq!(workspace["lms_enabled"], false);
        assert_eq!(
            workspace["sessions"].as_array().map(Vec::len),
            Some(extended.len())
        );
        db.sql(&format!(
            "update public.course_enrolments set status = 'removed'\n      where course_run_id = {} and user_id = {}",
            q(&run),
            q(&learner)
        ))
        .await?;
        assert_eq!(schedule_notice(db, &learner).await?, None);
        println!(
            "PASS course dates stay linked after downgrade to Standard and removal hides the notice"
        );
    } else {
        rpc(
            db,
            &manager,
            "set_company_premium",
            &[json!(company), json!(false), json!(1), json!(random_uuid())],
        )
        .await?;
        assert_eq!(schedule_notice(db, &learner).await?, None);
        println!("PASS the historical Premium-only notice hides dates when Premium is paused");
    }

    Ok(())
}
