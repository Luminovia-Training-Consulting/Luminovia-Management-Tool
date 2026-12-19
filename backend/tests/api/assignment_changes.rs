//! Ported from `scripts/assignment-changes-api-check.mjs`.
//! Exercises shared proposals with real Auth identities and the documented REST contract.

use std::sync::Arc;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::academy::format_utc_millis;
use crate::qa::api::{ApiFixture, TestActor, with_api_fixture};
use crate::qa::contracts::documented_rpc;
use crate::qa::db::q;
use crate::qa::util::{QaError, random_uuid};

/// Shifts `starts_at`/`ends_at` timestamps by `days` days and formats them as canonical UTC ISO-8601.
fn move_sessions(rows: &[Value], days: i64) -> Result<Value, QaError> {
    let shift_ms = days * 86_400_000;
    let mut moved = Vec::with_capacity(rows.len());
    for row in rows {
        let starts_str = row["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("schedule row missing starts_at"))?;
        let ends_str = row["ends_at"]
            .as_str()
            .ok_or_else(|| QaError::new("schedule row missing ends_at"))?;
        let starts_dt = OffsetDateTime::parse(starts_str, &Rfc3339)
            .map_err(|err| QaError::new(format!("invalid starts_at {starts_str}: {err}")))?;
        let ends_dt = OffsetDateTime::parse(ends_str, &Rfc3339)
            .map_err(|err| QaError::new(format!("invalid ends_at {ends_str}: {err}")))?;
        let starts_ms = (starts_dt.unix_timestamp_nanos() / 1_000_000) as i64 + shift_ms;
        let ends_ms = (ends_dt.unix_timestamp_nanos() / 1_000_000) as i64 + shift_ms;
        moved.push(json!({
            "starts_at": format_utc_millis(starts_ms)?,
            "ends_at": format_utc_millis(ends_ms)?,
        }));
    }
    Ok(Value::Array(moved))
}

/// Seeds a pre-existing agreement proposal before exercising its current review and settlement routes
/// (ported from `scripts/testing/legacy-assignment-draft.mjs`).
async fn legacy_assignment_draft(
    fixture: &ApiFixture,
    claim: &str,
    requester: &str,
    reason: &str,
    changes: &Value,
) -> Result<String, QaError> {
    let changes_json = serde_json::to_string(changes)?;
    fixture
        .sql(&format!(
            "with source as (\n    select private.assignment_change_source({}) as original\n  )\n  insert into private.assignment_change_requests (\n    claim_id,requester_id,lecturer_id,reason,original,proposed,source_hash\n  )\n  select {},{},(original->>'lecturer_id')::uuid,{},original,\n    private.assignment_change_normalize(original,{}::jsonb),md5(original::text)\n  from source returning id",
            q(claim),
            q(claim),
            q(requester),
            q(reason),
            q(&changes_json),
        ))
        .await
}

async fn read_change(who: &TestActor, id: &str) -> Result<Value, QaError> {
    documented_rpc(
        &who.client,
        "assignment_changes",
        json!({ "p_id": id }),
        200,
        None,
    )
    .await
}

async fn change_action(
    who: &TestActor,
    id: &str,
    action: &str,
    version: i64,
    expected_status: u16,
    expected_code: Option<&str>,
    request_id: String,
) -> Result<Value, QaError> {
    documented_rpc(
        &who.client,
        "assignment_change_action",
        json!({
            "p_id": id,
            "p_action": action,
            "p_expected_version": version,
            "p_note": "",
            "p_request_id": request_id,
        }),
        expected_status,
        expected_code,
    )
    .await
}

async fn current_version(staff: &TestActor, id: &str) -> Result<i64, QaError> {
    let rows = read_change(staff, id).await?;
    rows[0]["version"]
        .as_i64()
        .ok_or_else(|| QaError::new(format!("change {id} missing integer version")))
}

async fn approve_group(
    staff: &TestActor,
    first: &TestActor,
    second: &TestActor,
    id: &str,
    sibling: &str,
) -> Result<(), QaError> {
    for (change_id, lecturer) in [(id, first), (sibling, second)] {
        let v_staff = current_version(staff, change_id).await?;
        change_action(
            staff,
            change_id,
            "accept",
            v_staff,
            200,
            None,
            random_uuid(),
        )
        .await?;
        let v_lecturer = current_version(staff, change_id).await?;
        change_action(
            lecturer,
            change_id,
            "accept",
            v_lecturer,
            200,
            None,
            random_uuid(),
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn api_assignment_changes() {
    if !qa::require_portal_test_mode("api_assignment_changes") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let staff = fixture.actor("amendment-admin", "admin").await?;
        let first = fixture.actor("amendment-lecturer-a", "lecturer").await?;
        let second = fixture.actor("amendment-lecturer-b", "lecturer").await?;
        let customer = fixture.actor("amendment-customer", "client").await?;
        let foreign = fixture.actor("amendment-foreign", "client").await?;
        let participant = fixture.actor("amendment-participant", "participant").await?;
        let anonymous = fixture.anon_client()?;

        let company = random_uuid();
        let other_company = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let first_job = random_uuid();
        let second_job = random_uuid();
        let claim_a = random_uuid();
        let claim_b = random_uuid();

        let users = [
            &staff.id,
            &first.id,
            &second.id,
            &customer.id,
            &foreign.id,
            &participant.id,
        ]
        .into_iter()
        .map(|id| q(id))
        .collect::<Vec<_>>()
        .join(",");
        let claims = [q(&claim_a), q(&claim_b)].join(",");
        let jobs = [q(&first_job), q(&second_job)].join(",");
        let changes =
            format!("select id from private.assignment_change_requests where claim_id in ({claims})");
        let amendments =
            format!("select id from private.assignment_amendments where claim_id in ({claims})");

        let cleanup_sql = format!(
            "\n    begin;\n    set local session_replication_role=replica;\n    delete from private.assignment_financial_amendments where amendment_id in ({amendments});\n    delete from private.assignment_session_supersessions where amendment_id in ({amendments});\n    delete from private.assignment_amendments where claim_id in ({claims});\n    delete from private.assignment_change_operations where actor_id in ({users});\n    delete from private.assignment_change_events where change_id in ({changes});\n    delete from private.assignment_change_requests where claim_id in ({claims});\n    delete from public.notifications where user_id in ({users});\n    delete from public.assignment_sessions where claim_id in ({claims});\n    delete from public.claim_events where claim_id in ({claims});\n    delete from public.job_claims where id in ({claims});\n    delete from public.job_sessions where job_id in ({jobs});\n    delete from public.jobs where id in ({jobs});\n    delete from public.course_sessions where course_run_id={run_q};\n    delete from public.course_runs where id={run_q};\n    delete from public.course_templates where id={template_q};\n    delete from public.client_organisation_memberships where user_id in ({users});\n    delete from public.organisations where id in ({company_q},{other_q});\n    commit;\n  ",
            run_q = q(&run),
            template_q = q(&template),
            company_q = q(&company),
            other_q = q(&other_company),
        );
        let cleanup_fixture = Arc::clone(&fixture);
        fixture.defer(async move {
            cleanup_fixture.sql(&cleanup_sql).await?;
            Ok(())
        });

        fixture
            .sql(&format!(
                "\n    insert into public.organisations(id,name) values\n      ({company_q},'Fictional shared course customer'),({other_q},'Fictional foreign customer');\n    insert into public.client_organisation_memberships(user_id,organisation_id) values\n      ({customer_q},{company_q}),({foreign_q},{other_q});\n    insert into public.course_templates(id,title) values ({template_q},'Fictional shared course');\n    insert into public.course_runs(id,template_id,organisation_id,time_zone,published)\n      values ({run_q},{template_q},{company_q},'Australia/Brisbane',true);\n    insert into public.course_sessions(course_run_id,starts_at,ends_at)\n      select {run_q}, date_trunc('day',now()) + d * interval '1 day',\n        date_trunc('day',now()) + d * interval '1 day' + interval '2 hours'\n      from (values(12),(13)) days(d);\n    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)\n      values ({first_job_q},{run_q},'Fictional shared course','Fictional shared course customer','online','filled',150,150,'AUD','fixed_total','Fictional original terms A'),\n        ({second_job_q},{run_q},'Fictional shared course','Fictional shared course customer','online','filled',90,90,'EUR','fixed_total','Fictional original terms B');\n    insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)\n      select job,id,starts_at,ends_at from public.course_sessions\n      cross join (values({first_job_q}::uuid),({second_job_q}::uuid)) jobs(job)\n      where course_run_id={run_q};\n    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)\n      values ({claim_a_q},{first_job_q},{first_q},gen_random_uuid(),150,150,'AUD','fixed_total','Fictional original terms A',1),\n        ({claim_b_q},{second_job_q},{second_q},gen_random_uuid(),90,90,'EUR','fixed_total','Fictional original terms B',1);\n    insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n      select claim.id,claim.lecturer_id,slot.starts_at,slot.ends_at from public.job_claims claim\n      join public.job_sessions slot on slot.job_id=claim.job_id where claim.id in ({claims});\n  ",
                company_q = q(&company),
                other_q = q(&other_company),
                customer_q = q(&customer.id),
                foreign_q = q(&foreign.id),
                template_q = q(&template),
                run_q = q(&run),
                first_job_q = q(&first_job),
                second_job_q = q(&second_job),
                first_q = q(&first.id),
                second_q = q(&second.id),
                claim_a_q = q(&claim_a),
                claim_b_q = q(&claim_b),
            ))
            .await?;

        let schedule_sql = format!(
            "select jsonb_agg(jsonb_build_object(\n    'id',id,'starts_at',starts_at,'ends_at',ends_at) order by starts_at)\n    from public.course_sessions where course_run_id={}",
            q(&run)
        );
        let original: Value = serde_json::from_str(&fixture.sql(&schedule_sql).await?)?;
        let original_rows = original
            .as_array()
            .ok_or_else(|| QaError::new("schedule query must return JSON array"))?;

        let original_claims_sql = format!(
            "select jsonb_agg(to_jsonb(c) order by id)\n    from public.job_claims c where id in ({claims})"
        );
        let accepted_originals = fixture.sql(&original_claims_sql).await?;

        let sessions = move_sessions(original_rows, 2)?;
        let proposal = json!({
            "p_id": Value::Null,
            "p_claim_id": claim_a,
            "p_expected_version": 0,
            "p_request_id": random_uuid(),
            "p_payload": {
                "reason": "Fictional company rescheduling request",
                "changes": { "sessions": sessions },
            },
        });

        let sibling_of = |id: &str| {
            let f = Arc::clone(&fixture);
            let sql = format!(
                "select id from private.assignment_change_requests\n    where shared_schedule_group_id={} and claim_id={}",
                q(id),
                q(&claim_b)
            );
            async move { f.sql(&sql).await }
        };

        let candidates = documented_rpc(
            &customer.client,
            "changeable_assignments",
            json!({}),
            200,
            None,
        )
        .await?;
        assert!(
            candidates
                .as_array()
                .is_some_and(|rows| rows.iter().any(|row| {
                    row["claim_id"].as_str() == Some(claim_a.as_str())
                        && row["shared_schedule_only"].as_bool() == Some(true)
                })),
            "claimA should appear as shared_schedule_only candidate"
        );

        documented_rpc(
            &anonymous,
            "save_assignment_change",
            proposal.clone(),
            401,
            Some("42501"),
        )
        .await?;
        documented_rpc(
            &participant.client,
            "save_assignment_change",
            proposal.clone(),
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(
            &foreign.client,
            "save_assignment_change",
            proposal.clone(),
            403,
            Some("42501"),
        )
        .await?;

        let mut customer_with_amount = proposal.clone();
        customer_with_amount["p_payload"]["changes"] = json!({
            "sessions": sessions,
            "amount": 180,
            "total_amount": 180,
        });
        documented_rpc(
            &customer.client,
            "save_assignment_change",
            customer_with_amount,
            403,
            Some("42501"),
        )
        .await?;

        let mut bad_reason = proposal.clone();
        bad_reason["p_payload"] = json!({
            "reason": "bad",
            "changes": { "sessions": sessions },
        });
        documented_rpc(
            &customer.client,
            "save_assignment_change",
            bad_reason,
            400,
            Some("22023"),
        )
        .await?;

        let id_val = documented_rpc(
            &customer.client,
            "save_assignment_change",
            proposal.clone(),
            200,
            None,
        )
        .await?;
        assert_eq!(
            documented_rpc(
                &customer.client,
                "save_assignment_change",
                proposal.clone(),
                200,
                None,
            )
            .await?,
            id_val
        );
        let id = id_val
            .as_str()
            .ok_or_else(|| QaError::new("save_assignment_change must return id string"))?
            .to_owned();

        let mut mismatched_reason = proposal.clone();
        mismatched_reason["p_payload"]["reason"] = json!("Fictional request UUID mismatch");
        documented_rpc(
            &customer.client,
            "save_assignment_change",
            mismatched_reason,
            400,
            Some("22023"),
        )
        .await?;

        assert_eq!(
            documented_rpc(&foreign.client, "assignment_changes", json!({}), 200, None).await?,
            json!([])
        );
        documented_rpc(
            &foreign.client,
            "assignment_changes",
            json!({ "p_id": id }),
            403,
            Some("42501"),
        )
        .await?;

        let submit = random_uuid();
        assert_eq!(
            change_action(&customer, &id, "submit", 1, 200, None, submit.clone()).await?,
            id_val
        );
        assert_eq!(
            change_action(&customer, &id, "submit", 1, 200, None, submit).await?,
            id_val
        );

        let company_row = read_change(&customer, &id).await?[0].clone();
        assert_eq!(company_row["original"]["amount"], Value::Null);
        assert_eq!(company_row["proposed"]["terms"], Value::Null);
        assert_eq!(read_change(&staff, &id).await?[0]["can_coordinate"], json!(true));

        let company_version = company_row["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("companyRow missing integer version"))?;
        change_action(
            &customer,
            &id,
            "coordinate",
            company_version,
            403,
            Some("42501"),
            random_uuid(),
        )
        .await?;
        change_action(
            &staff,
            &id,
            "coordinate",
            1,
            409,
            Some("40001"),
            random_uuid(),
        )
        .await?;
        change_action(
            &staff,
            &id,
            "coordinate",
            company_version,
            200,
            None,
            random_uuid(),
        )
        .await?;

        let sibling = sibling_of(&id).await?;
        assert!(!sibling.is_empty(), "expected sibling change request");
        let current = current_version(&staff, &id).await?;
        change_action(
            &participant,
            &id,
            "accept",
            current,
            403,
            Some("42501"),
            random_uuid(),
        )
        .await?;
        change_action(
            &second,
            &id,
            "accept",
            current,
            403,
            Some("42501"),
            random_uuid(),
        )
        .await?;
        change_action(
            &staff,
            &id,
            "apply",
            current,
            409,
            Some("PT409"),
            random_uuid(),
        )
        .await?;

        let schedule_now: Value = serde_json::from_str(&fixture.sql(&schedule_sql).await?)?;
        assert_eq!(schedule_now, original);

        approve_group(&staff, &first, &second, &id, &sibling).await?;
        let apply = random_uuid();
        let before_apply = current_version(&staff, &id).await?;
        let (apply_a, apply_b) = tokio::join!(
            change_action(&staff, &id, "apply", before_apply, 200, None, apply.clone()),
            change_action(&staff, &id, "apply", before_apply, 200, None, apply),
        );
        assert_eq!(vec![apply_a?, apply_b?], vec![id_val.clone(), id_val.clone()]);

        let updated_schedule: Value = serde_json::from_str(&fixture.sql(&schedule_sql).await?)?;
        let updated_rows = updated_schedule
            .as_array()
            .ok_or_else(|| QaError::new("updated schedule must be array"))?;
        assert_eq!(move_sessions(updated_rows, 0)?, sessions);
        assert_eq!(fixture.sql(&original_claims_sql).await?, accepted_originals);
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from private.assignment_amendments\n    where claim_id in ({claims})"
                ))
                .await?,
            "2"
        );

        let new_terms = "Fictional approved lecturer-specific terms";
        let current_schedule: Value = serde_json::from_str(&fixture.sql(&schedule_sql).await?)?;
        let current_rows = current_schedule
            .as_array()
            .ok_or_else(|| QaError::new("current schedule must be array"))?;
        let commercial_dates = move_sessions(current_rows, 2)?;
        let commercial_changes = json!({
            "sessions": commercial_dates,
            "amount": 175,
            "total_amount": 175,
            "terms": new_terms,
        });
        let commercial_reason = "Fictional finance and schedule review";
        let mut staff_proposal = proposal.clone();
        staff_proposal["p_request_id"] = json!(random_uuid());
        staff_proposal["p_payload"] = json!({
            "reason": commercial_reason,
            "changes": commercial_changes,
        });
        documented_rpc(
            &staff.client,
            "save_assignment_change",
            staff_proposal,
            400,
            Some("22023"),
        )
        .await?;

        let finance_id = legacy_assignment_draft(
            &fixture,
            &claim_a,
            &staff.id,
            commercial_reason,
            &commercial_changes,
        )
        .await?;
        change_action(&staff, &finance_id, "submit", 1, 200, None, random_uuid()).await?;
        let finance_sibling = sibling_of(&finance_id).await?;
        assert!(
            !finance_sibling.is_empty(),
            "expected finance sibling change request"
        );

        let proposed_finance = read_change(&first, &finance_id).await?[0].clone();
        let proposed_sibling = read_change(&second, &finance_sibling).await?[0].clone();
        crate::qa::util::assert_json_num_eq(
            &proposed_finance["proposed"]["amount"],
            175.0,
            "proposed_finance.proposed.amount",
        );
        assert_eq!(proposed_finance["proposed"]["terms"], json!(new_terms));
        crate::qa::util::assert_json_num_eq(
            &proposed_sibling["proposed"]["amount"],
            90.0,
            "proposed_sibling.proposed.amount",
        );
        assert_eq!(
            proposed_sibling["proposed"]["terms"],
            json!("Fictional original terms B")
        );

        documented_rpc(
            &second.client,
            "assignment_changes",
            json!({ "p_id": finance_id }),
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(
            &customer.client,
            "assignment_changes",
            json!({ "p_id": finance_id }),
            403,
            Some("42501"),
        )
        .await?;

        approve_group(&staff, &first, &second, &finance_id, &finance_sibling).await?;
        let finance_version = current_version(&staff, &finance_id).await?;
        change_action(
            &staff,
            &finance_id,
            "apply",
            finance_version,
            200,
            None,
            random_uuid(),
        )
        .await?;

        let final_schedule: Value = serde_json::from_str(&fixture.sql(&schedule_sql).await?)?;
        let final_rows = final_schedule
            .as_array()
            .ok_or_else(|| QaError::new("final schedule must be array"))?;
        assert_eq!(move_sessions(final_rows, 0)?, commercial_dates);
        assert_eq!(fixture.sql(&original_claims_sql).await?, accepted_originals);
        let applied = read_change(&staff, &finance_id).await?[0].clone();
        assert_eq!(applied["status"], json!("applied"));
        crate::qa::util::assert_json_num_eq(
            &applied["proposed"]["amount"],
            175.0,
            "applied.proposed.amount",
        );
        crate::qa::util::assert_json_num_eq(
            &read_change(&second, &finance_sibling).await?[0]["proposed"]["amount"],
            90.0,
            "applied sibling proposed.amount",
        );

        println!(
            "PASS real HTTP shared proposals and targeted compensation, company and role scope, invalid and conflicting requests, atomic consent, exact retries and immutable original agreements"
        );
        Ok(())
    })
    .await
    .expect("api_assignment_changes failed");
}
