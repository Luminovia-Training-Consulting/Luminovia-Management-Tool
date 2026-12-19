//! Ported from `scripts/delivery-api-check.mjs`.
//! Actual Auth/password-only authentication/REST delivery, independent review and customer isolation.

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

fn parse_rfc3339(val: &Value, label: &str) -> Result<OffsetDateTime, QaError> {
    let s = val
        .as_str()
        .ok_or_else(|| QaError::new(format!("{label}: expected timestamp string, got {val}")))?;
    OffsetDateTime::parse(s, &Rfc3339)
        .map_err(|err| QaError::new(format!("{label}: invalid RFC3339 {s:?}: {err}")))
}

async fn call_rpc(who: &TestActor, name: &str, args: Value) -> Result<Value, QaError> {
    checked(who.client.rpc(name, args).await?, name)
}

#[tokio::test]
async fn api_delivery() {
    if !qa::require_portal_test_mode("api_delivery") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let teacher = fixture.actor("delivery-teacher", "lecturer").await?;
        let peer = fixture.actor("delivery-peer", "lecturer").await?;
        let manager = fixture.actor("delivery-manager", "admin").await?;
        let customer = fixture.actor("delivery-customer", "client").await?;
        let outsider = fixture.actor("delivery-outsider", "client").await?;

        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let session = random_uuid();

        let users = [&teacher.id, &peer.id, &manager.id, &customer.id, &outsider.id]
            .into_iter()
            .map(|id| q(id))
            .collect::<Vec<_>>()
            .join(",");

        // Only this canonical disposable API stack permits privileged fixture cleanup.
        // Transaction-local replica mode removes our immutable test evidence; it never
        // changes a trigger definition or grants a product mutation bypass.
        {
            let fixture_ref = fixture.clone();
            let users_c = users.clone();
            let session_c = session.clone();
            let claim_c = claim.clone();
            let job_c = job.clone();
            let run_c = run.clone();
            let template_c = template.clone();
            let org_c = org.clone();
            let other_org_c = other_org.clone();
            fixture.defer(async move {
                fixture_ref
                    .sql(&format!(
                        "begin;set local session_replication_role=replica;\n\
                         delete from private.delivery_operations where actor_id in({users_c});\n\
                         delete from private.delivery_events where session_id={session_q};\n\
                         delete from private.delivery_submissions where session_id={session_q};\n\
                         delete from private.delivery_records where session_id={session_q};\n\
                         delete from public.notifications where user_id in({users_c});\n\
                         delete from public.assignment_sessions where id={session_q};\n\
                         delete from public.job_claims where id={claim_q};\n\
                         delete from public.jobs where id={job_q};\n\
                         delete from public.course_runs where id={run_q};\n\
                         delete from public.course_templates where id={template_q};\n\
                         delete from public.client_organisation_memberships where user_id in({users_c});\n\
                         delete from public.organisations where id in({org_q},{other_org_q});commit;",
                        session_q = q(&session_c),
                        claim_q = q(&claim_c),
                        job_q = q(&job_c),
                        run_q = q(&run_c),
                        template_q = q(&template_c),
                        org_q = q(&org_c),
                        other_org_q = q(&other_org_c),
                    ))
                    .await?;
                Ok(())
            });
        }

        fixture
            .sql(&format!(
                "insert into public.organisations(id,name) values({org_q},'Fictional delivery API customer'),({other_org_q},'Fictional delivery API outsider');\n\
                 insert into public.client_organisation_memberships(user_id,organisation_id) values({cust_q},{org_q}),({out_q},{other_org_q});\n\
                 insert into public.course_templates(id,title) values({template_q},'Fictional API delivery template');\n\
                 insert into public.course_runs(id,template_id,organisation_id,time_zone) values({run_q},{template_q},{org_q},'Europe/Berlin');\n\
                 insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,amount,currency,rate_unit,total_amount,terms) values({job_q},{run_q},'Fictional API delivery block','Fictional API delivery customer','online','filled','https://example.invalid/class',125,'AUD','fixed_total',125,'Fictional immutable fee');\n\
                 insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values({claim_q},{job_q},{teach_q},{idem_q},125,'AUD','fixed_total',125,'Fictional immutable fee',1);\n\
                 insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values({session_q},{claim_q},{teach_q},'2001-01-01T09:00:00Z','2001-01-01T10:00:00Z');",
                org_q = q(&org),
                other_org_q = q(&other_org),
                cust_q = q(&customer.id),
                out_q = q(&outsider.id),
                template_q = q(&template),
                run_q = q(&run),
                job_q = q(&job),
                claim_q = q(&claim),
                teach_q = q(&teacher.id),
                idem_q = q(&random_uuid()),
                session_q = q(&session),
            ))
            .await?;

        let base_payload = json!({
            "outcome": "partial",
            "actual_start": "2001-01-01T09:00:00Z",
            "actual_end": "2001-01-01T09:30:00Z",
            "time_zone": "Europe/Berlin",
            "notes": "Fictional internal connection interruption",
            "correction_reason": "",
        });
        let args = json!({
            "p_session_id": session,
            "p_expected_version": 0,
            "p_payload": base_payload,
            "p_request_id": random_uuid(),
        });

        let new_session = teacher
            .client
            .rpc("delivery_session", json!({ "p_session_id": session }))
            .await?;
        assert_eq!(new_session.error_code(), Some("42501"));
        assert_eq!(new_session.status, 403);

        let new_draft = teacher
            .client
            .rpc("save_delivery_draft", args.clone())
            .await?;
        assert_eq!(new_draft.error_code(), Some("42501"));
        assert_eq!(new_draft.status, 403);

        assert_eq!(
            call_rpc(&teacher, "delivery_sessions", json!({ "p_scope": "own" })).await?["items"],
            json!([])
        );

        fixture
            .sql(&format!(
                "insert into private.delivery_records(session_id) values({});",
                q(&session)
            ))
            .await?;

        assert_eq!(
            peer.client
                .rpc("delivery_session", json!({ "p_session_id": session }))
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            call_rpc(&teacher, "delivery_sessions", json!({ "p_scope": "own" })).await?["items"][0]
                ["session_id"],
            session
        );

        let draft = call_rpc(&teacher, "save_delivery_draft", args.clone()).await?;
        assert_eq!(draft["version"], 1);

        let submit_args = json!({
            "p_session_id": session,
            "p_expected_version": 1,
            "p_request_id": random_uuid(),
        });
        let submitted = call_rpc(&teacher, "submit_delivery", submit_args.clone()).await?;
        assert_eq!(submitted["status"], "submitted");
        assert_eq!(
            call_rpc(&teacher, "submit_delivery", submit_args.clone()).await?,
            submitted
        );

        let decision = json!({
            "p_session_id": session,
            "p_expected_version": 2,
            "p_action": "confirm",
            "p_note": "Reviewed fictional evidence",
            "p_request_id": random_uuid(),
        });
        let mut decision_2 = decision.clone();
        decision_2["p_request_id"] = json!(random_uuid());
        let (r1, r2) = tokio::join!(
            manager.client.rpc("review_delivery", decision.clone()),
            manager.client.rpc("review_delivery", decision_2),
        );
        let results = [r1?, r2?];
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        let stale = results
            .iter()
            .find(|r| r.error.is_some())
            .ok_or_else(|| QaError::new("expected one stale review_delivery conflict"))?;
        assert_eq!(stale.status, 409);
        assert_eq!(stale.error_code(), Some("PT409"));

        let client_rows =
            call_rpc(&customer, "delivery_sessions", json!({ "p_scope": "customer" })).await?;
        assert_eq!(
            client_rows["items"]
                .as_array()
                .ok_or_else(|| QaError::new("customer delivery_sessions items must be array"))?
                .len(),
            1
        );
        assert_eq!(client_rows["items"][0]["submission"]["notes"], Value::Null);
        assert_eq!(client_rows["items"][0]["invoice_id"], Value::Null);

        assert_eq!(
            call_rpc(&outsider, "delivery_sessions", json!({ "p_scope": "customer" })).await?
                ["items"]
            .as_array()
            .ok_or_else(|| QaError::new("outsider delivery_sessions items must be array"))?
            .len(),
            0
        );

        assert_eq!(
            outsider
                .client
                .rpc(
                    "confirm_customer_delivery",
                    json!({
                        "p_session_id": session,
                        "p_expected_version": 3,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        call_rpc(
            &customer,
            "confirm_customer_delivery",
            json!({
                "p_session_id": session,
                "p_expected_version": 3,
                "p_request_id": random_uuid(),
            }),
        )
        .await?;

        fixture
            .sql(&format!(
                "update public.assignment_sessions set released_at=now() where id={}",
                q(&session)
            ))
            .await?;

        let before_review = teacher
            .client
            .rpc(
                "save_delivery_draft",
                json!({
                    "p_session_id": session,
                    "p_expected_version": 4,
                    "p_payload": base_payload,
                    "p_request_id": random_uuid(),
                }),
            )
            .await?;
        assert_eq!(before_review.status, 403);

        call_rpc(
            &manager,
            "review_delivery",
            json!({
                "p_session_id": session,
                "p_expected_version": 4,
                "p_action": "request_correction",
                "p_note": "Please explain fictional missing minutes",
                "p_request_id": random_uuid(),
            }),
        )
        .await?;

        let mut corrected_payload = base_payload.clone();
        corrected_payload["actual_end"] = json!("2001-01-01T09:45:00Z");
        corrected_payload["correction_reason"] =
            json!("Corrected fictional interruption duration");
        call_rpc(
            &teacher,
            "save_delivery_draft",
            json!({
                "p_session_id": session,
                "p_expected_version": 5,
                "p_payload": corrected_payload,
                "p_request_id": random_uuid(),
            }),
        )
        .await?;

        let corrected = call_rpc(
            &teacher,
            "submit_delivery",
            json!({
                "p_session_id": session,
                "p_expected_version": 6,
                "p_request_id": random_uuid(),
            }),
        )
        .await?;
        crate::qa::util::assert_json_num_eq(
            &corrected["actual_minutes"],
            45.0,
            "corrected.actual_minutes",
        );
        assert_eq!(corrected["submission"]["revision"], 2);

        let history =
            call_rpc(&teacher, "delivery_history", json!({ "p_session_id": session })).await?;
        let submissions = history["submissions"]
            .as_array()
            .ok_or_else(|| QaError::new("delivery_history submissions must be array"))?;
        assert_eq!(submissions.len(), 2);
        assert_eq!(
            parse_rfc3339(&submissions[0]["scheduled_end"], "submissions[0].scheduled_end")?,
            parse_rfc3339(&submissions[1]["scheduled_end"], "submissions[1].scheduled_end")?,
        );
        assert_eq!(
            parse_rfc3339(&submissions[0]["actual_end"], "submissions[0].actual_end")?,
            parse_rfc3339(&corrected_payload["actual_end"], "corrected_payload.actual_end")?,
        );
        assert!(
            history["events"]
                .as_array()
                .is_some_and(|events| events.iter().any(|e| e["action"] == "customer_confirmed"))
        );

        assert_eq!(
            customer
                .client
                .rpc("delivery_history", json!({ "p_session_id": session }))
                .await?
                .error_code(),
            Some("42501")
        );

        let before = checked(
            fixture
                .service
                .from("job_claims")
                .select("amount,currency,total_amount,terms,terms_version")
                .eq("id", &claim)
                .single()
                .execute()
                .await?,
            "read preserved AUD job_claim",
        )?;
        crate::qa::util::assert_json_num_eq(&before["amount"], 125.0, "before.amount");
        assert_eq!(before["currency"], "AUD");
        crate::qa::util::assert_json_num_eq(&before["total_amount"], 125.0, "before.total_amount");
        assert_eq!(before["terms"], "Fictional immutable fee");
        assert_eq!(before["terms_version"], 1);

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &teacher.id)
                .execute()
                .await?,
            "suspend teacher profile",
        )?;
        assert_eq!(
            teacher
                .client
                .rpc("delivery_history", json!({ "p_session_id": session }))
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS actual Auth/REST delivery: own sessions, persisted partial draft, idempotent submit, independent password-only authentication/concurrent review, isolated client confirmation, immutable correction history, preserved AUD agreement and suspended-token denial."
        );
        Ok(())
    })
    .await
    .expect("api_delivery failed");
}
