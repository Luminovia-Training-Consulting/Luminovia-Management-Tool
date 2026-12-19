//! Ported from `scripts/timesheets-finance-api-check.mjs`.
//! Actual Auth/password-only authentication/REST time evidence and stable permissioned printable facts.

use serde_json::json;

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

fn is_lower_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[tokio::test]
async fn api_timesheets_finance() {
    if !qa::require_portal_test_mode("api_timesheets_finance") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("timesheet-owner", "lecturer").await?;
        let peer = fixture.actor("timesheet-peer", "lecturer").await?;
        let manager = fixture.actor("timesheet-reviewer", "management").await?;

        let ids = [owner.id.clone(), peer.id.clone(), manager.id.clone()];
        let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let job = random_uuid();
        let claim = random_uuid();
        let session = random_uuid();
        let time = random_uuid();

        {
            let fixture_ref = fixture.clone();
            let ids_q = ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
            let time_c = time.clone();
            let claim_c = claim.clone();
            let job_c = job.clone();
            fixture.defer(async move {
                fixture_ref
                    .sql(&format!(
                        "delete from private.teaching_timesheet_history where timesheet_id = {time_q};\
                         delete from private.teaching_timesheet_requests where actor_id in ({ids_q});\
                         delete from private.teaching_timesheets where id = {time_q};\
                         delete from public.notifications where user_id in ({ids_q});\
                         delete from public.assignment_sessions where claim_id = {claim_q};\
                         delete from public.job_claims where id = {claim_q};\
                         delete from public.jobs where id = {job_q};",
                        time_q = q(&time_c),
                        claim_q = q(&claim_c),
                        job_q = q(&job_c),
                    ))
                    .await?;
                Ok(())
            });
        }

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "time_zone": "UTC" }))
                .in_list("id", &id_refs)
                .execute()
                .await?,
            "set UTC time_zone for timesheet actors",
        )?;
        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": job,
                    "title": "Fictional actual time evidence",
                    "customer_name": "Fictional time API academy",
                    "delivery_type": "online",
                    "status": "filled",
                    "amount": 301,
                    "total_amount": 301,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Immutable fee independent of recorded hours",
                }))
                .execute()
                .await?,
            "insert timesheet job fixture",
        )?;
        checked(
            fixture
                .service
                .from("job_claims")
                .insert(json!({
                    "id": claim,
                    "job_id": job,
                    "lecturer_id": owner.id,
                    "idempotency_key": random_uuid(),
                    "amount": 301,
                    "total_amount": 301,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Immutable fee independent of recorded hours",
                    "terms_version": 1,
                }))
                .execute()
                .await?,
            "insert timesheet job_claim fixture",
        )?;
        checked(
            fixture
                .service
                .from("assignment_sessions")
                .insert(json!({
                    "id": session,
                    "claim_id": claim,
                    "lecturer_id": owner.id,
                    "starts_at": "2020-01-06T08:00:00Z",
                    "ends_at": "2020-01-06T16:00:00Z",
                }))
                .execute()
                .await?,
            "insert timesheet assignment_session fixture",
        )?;

        let args = json!({ "p_from": "2020-01-01", "p_until": "2020-02-01", "p_all": false });
        let payload = json!({
            "session_id": session,
            "starts_at": "2020-01-06T08:00:00Z",
            "ends_at": "2020-01-06T16:00:00Z",
            "break_minutes": 30,
            "note": "Fictional completed teaching evidence",
        });

        assert_eq!(
            peer.client
                .rpc(
                    "save_timesheet",
                    json!({
                        "p_id": time,
                        "p_payload": payload,
                        "p_expected_version": 0,
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let mut forged_approved = payload.clone();
        forged_approved["state"] = json!("approved");
        assert_eq!(
            owner
                .client
                .rpc(
                    "save_timesheet",
                    json!({
                        "p_id": time,
                        "p_payload": forged_approved,
                        "p_expected_version": 0,
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        let save_args = json!({
            "p_id": time,
            "p_payload": payload,
            "p_expected_version": 0,
        });
        let mut current = checked(
            owner.client.rpc("save_timesheet", save_args.clone()).await?,
            "save initial timesheet",
        )?;
        assert_eq!(current["minutes"], 450);
        assert_eq!(current["state"], "draft");
        assert_eq!(current["version"], 1);
        assert_eq!(
            checked(
                owner.client.rpc("save_timesheet", save_args).await?,
                "idempotent save_timesheet retry",
            )?,
            current
        );

        let mut payload_v1 = payload.clone();
        payload_v1["note"] = json!("Fictional exact version 1");
        let mut payload_v2 = payload.clone();
        payload_v2["note"] = json!("Fictional exact version 2");
        let (save_1, save_2) = tokio::join!(
            owner.client.rpc(
                "save_timesheet",
                json!({
                    "p_id": time,
                    "p_payload": payload_v1,
                    "p_expected_version": 1,
                }),
            ),
            owner.client.rpc(
                "save_timesheet",
                json!({
                    "p_id": time,
                    "p_payload": payload_v2,
                    "p_expected_version": 1,
                }),
            ),
        );
        let saves = [save_1?, save_2?];
        assert_eq!(saves.iter().filter(|r| r.is_ok()).count(), 1);
        let conflict = saves
            .iter()
            .find(|r| r.error.is_some())
            .ok_or_else(|| QaError::new("expected one CAS conflict"))?;
        assert_eq!(conflict.error_code(), Some("40001"));
        current = saves
            .iter()
            .find(|r| r.is_ok())
            .and_then(|r| r.data.clone())
            .ok_or_else(|| QaError::new("expected one successful save"))?;

        let peer_timesheets = checked(
            peer.client.rpc("timesheets", args.clone()).await?,
            "peer timesheets",
        )?;
        assert_eq!(
            peer_timesheets["items"]
                .as_array()
                .ok_or_else(|| QaError::new("peer timesheets items must be array"))?
                .len(),
            0
        );

        let mut mgr_args = args.clone();
        mgr_args["p_all"] = json!(true);
        let management_timesheets = checked(
            manager.client.rpc("timesheets", mgr_args.clone()).await?,
            "management timesheets",
        )?;
        assert_eq!(management_timesheets["can_review"], true);
        assert!(
            management_timesheets["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["id"] == time))
        );

        let submit = json!({
            "p_id": time,
            "p_action": "submit",
            "p_expected_version": current["version"],
            "p_request_id": random_uuid(),
            "p_reason": "",
        });
        current = checked(
            owner.client.rpc("manage_timesheet", submit.clone()).await?,
            "submit timesheet",
        )?;
        assert_eq!(current["state"], "submitted");
        assert_eq!(
            checked(
                owner.client.rpc("manage_timesheet", submit).await?,
                "idempotent submit timesheet",
            )?,
            current
        );

        let review = json!({
            "p_id": time,
            "p_action": "approve",
            "p_expected_version": current["version"],
            "p_request_id": random_uuid(),
            "p_reason": "Fictional reviewed hours",
        });
        assert_eq!(
            owner
                .client
                .rpc("manage_timesheet", review.clone())
                .await?
                .error_code(),
            Some("42501")
        );

        fixture.password_only(&manager.client).await?;
        current = checked(
            manager.client.rpc("manage_timesheet", review).await?,
            "manager approve timesheet",
        )?;
        assert_eq!(current["state"], "approved");

        assert_eq!(
            owner
                .client
                .rpc(
                    "save_timesheet",
                    json!({
                        "p_id": time,
                        "p_payload": payload,
                        "p_expected_version": current["version"],
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );
        assert_eq!(
            peer.client
                .rpc("timesheet_history", json!({ "p_id": time }))
                .await?
                .error_code(),
            Some("42501")
        );

        let history = checked(
            owner
                .client
                .rpc("timesheet_history", json!({ "p_id": time }))
                .await?,
            "owner timesheet_history",
        )?;
        let history_arr = history
            .as_array()
            .ok_or_else(|| QaError::new("timesheet_history must return array"))?;
        assert_eq!(
            history_arr
                .iter()
                .filter(|entry| entry["action"] == "submit")
                .count(),
            1
        );
        let last_entry = history_arr
            .last()
            .ok_or_else(|| QaError::new("timesheet_history must not be empty"))?;
        assert_eq!(last_entry["after_state"]["state"], "approved");

        let confirmation = checked(
            owner
                .client
                .rpc("assignment_confirmation", json!({ "p_claim_id": claim }))
                .await?,
            "owner assignment_confirmation",
        )?;
        let hash = confirmation["hash"]
            .as_str()
            .ok_or_else(|| QaError::new("assignment_confirmation missing hash"))?;
        assert!(is_lower_sha256_hex(hash), "unexpected hash: {hash}");
        crate::qa::util::assert_json_num_eq(
            &confirmation["data"]["total_amount"],
            301.0,
            "confirmation.data.total_amount",
        );
        assert_eq!(
            checked(
                owner
                    .client
                    .rpc("assignment_confirmation", json!({ "p_claim_id": claim }))
                    .await?,
                "idempotent assignment_confirmation",
            )?,
            confirmation
        );
        assert_eq!(
            peer.client
                .rpc("assignment_confirmation", json!({ "p_claim_id": claim }))
                .await?
                .error_code(),
            Some("42501")
        );

        let statement = checked(
            owner.client.rpc("finance_statement", args.clone()).await?,
            "owner finance_statement",
        )?;
        assert_eq!(
            statement["data"]["claims"]
                .as_array()
                .ok_or_else(|| QaError::new("statement claims must be array"))?
                .len(),
            1
        );
        assert_eq!(statement["data"]["totals"][0]["currency"], "EUR");
        assert_eq!(statement["data"]["approved_minutes"][0]["minutes"], 450);
        assert!(!serde_json::to_string(&statement)?.contains("gross"));
        assert_eq!(
            checked(
                owner.client.rpc("finance_statement", args.clone()).await?,
                "idempotent finance_statement",
            )?,
            statement
        );

        let mgr_statement = checked(
            manager.client.rpc("finance_statement", mgr_args).await?,
            "manager finance_statement",
        )?;
        assert_eq!(
            mgr_statement["data"]["claims"]
                .as_array()
                .ok_or_else(|| QaError::new("manager statement claims must be array"))?
                .len(),
            1
        );

        let forecast = checked(
            manager
                .client
                .rpc(
                    "finance_forecast",
                    json!({
                        "p_from": args["p_from"],
                        "p_until": args["p_until"],
                        "p_pipeline_probability": 0.25,
                    }),
                )
                .await?,
            "manager finance_forecast",
        )?;
        assert_eq!(forecast["gross_authorized"], false);
        assert!(
            forecast["months"]
                .as_array()
                .is_some_and(|months| months.iter().all(|m| m["accepted_gross_known"].is_null()))
        );

        assert_eq!(
            owner
                .client
                .rpc(
                    "control_center",
                    json!({
                        "p_from": args["p_from"],
                        "p_until": args["p_until"],
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        let center = checked(
            manager
                .client
                .rpc(
                    "control_center",
                    json!({
                        "p_from": args["p_from"],
                        "p_until": args["p_until"],
                    }),
                )
                .await?,
            "manager control_center",
        )?;
        assert!(center["overdue_tasks"].is_array());

        assert_eq!(
            owner
                .client
                .rpc(
                    "finance_statement",
                    json!({
                        "p_from": args["p_from"],
                        "p_until": "infinity",
                        "p_all": args["p_all"],
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        let claim_row = checked(
            fixture
                .service
                .from("job_claims")
                .select("total_amount,terms")
                .eq("id", &claim)
                .single()
                .execute()
                .await?,
            "verify immutable job_claim total_amount",
        )?;
        crate::qa::util::assert_json_num_eq(
            &claim_row["total_amount"],
            301.0,
            "claim_row.total_amount",
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &owner.id)
                .execute()
                .await?,
            "suspend owner profile",
        )?;
        assert_eq!(
            owner
                .client
                .rpc("timesheets", args)
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            owner
                .client
                .rpc("assignment_confirmation", json!({ "p_claim_id": claim }))
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS real Auth/REST/password-only authentication own completed time, exact fields and CAS, idempotent submit, current financial review, immutable approval/history, stable owned facts/hash, unchanged compensation, original-currency/gross separation and active-token revocation."
        );
        Ok(())
    })
    .await
    .expect("api_timesheets_finance failed");
}
