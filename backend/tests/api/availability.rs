//! Ported from `scripts/availability-api-check.mjs`.
//! Real native Auth/password-only authentication/REST availability; never normal or hosted project data.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{ApiResponse, TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

async fn save_availability(
    who: &TestActor,
    key: &str,
    payload: &Value,
    version: i64,
) -> Result<ApiResponse<Value>, QaError> {
    who.client
        .rpc(
            "save_lecturer_availability",
            json!({
                "p_id": key,
                "p_payload": payload,
                "p_version": version,
            }),
        )
        .await
}

#[tokio::test]
async fn api_availability() {
    if !qa::require_portal_test_mode("api_availability") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let teacher = fixture.actor("availability-teacher", "lecturer").await?;
        let peer = fixture.actor("availability-peer", "lecturer").await?;
        let admin = fixture.actor("availability-admin", "admin").await?;

        fixture.seed_clean_cv(&teacher.id).await?;
        fixture.seed_active_contract(&teacher.id).await?;

        let id = random_uuid();
        let block = random_uuid();
        let job_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let run: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let template: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let organisation: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        {
            let fixture_ref = fixture.clone();
            let service = fixture.service.clone();
            let owners = [&teacher.id, &peer.id, &admin.id]
                .into_iter()
                .map(|v| q(v))
                .collect::<Vec<_>>()
                .join(",");
            let cleanup_jobs = Arc::clone(&job_ids);
            let cleanup_run = Arc::clone(&run);
            let cleanup_template = Arc::clone(&template);
            let cleanup_org = Arc::clone(&organisation);
            fixture.defer(async move {
                let job_snapshot = { cleanup_jobs.lock().expect("job_ids mutex").clone() };
                let run_snapshot = { cleanup_run.lock().expect("run mutex").clone() };
                let template_snapshot = { cleanup_template.lock().expect("template mutex").clone() };
                let org_snapshot = { cleanup_org.lock().expect("organisation mutex").clone() };

                fixture_ref
                    .sql(&format!(
                        "delete from public.lecturer_availability where user_id in({owners});\
                         delete from public.personal_events where user_id in({owners});\
                         delete from public.notifications where user_id in({owners});"
                    ))
                    .await?;

                if !job_snapshot.is_empty() {
                    let jobs = job_snapshot
                        .iter()
                        .map(|v| q(v))
                        .collect::<Vec<_>>()
                        .join(",");
                    fixture_ref
                        .sql(&format!(
                            "delete from public.chat_members where room_id in(select id from public.chat_rooms where job_id in({jobs}));\
                             delete from public.chat_rooms where job_id in({jobs});\
                             delete from public.claim_events where claim_id in(select id from public.job_claims where job_id in({jobs}));\
                             delete from public.assignment_sessions where claim_id in(select id from public.job_claims where job_id in({jobs}));\
                             delete from public.job_claims where job_id in({jobs});\
                             delete from public.job_sessions where job_id in({jobs});\
                             delete from public.job_requirements where job_id in({jobs});\
                             delete from public.jobs where id in({jobs})"
                        ))
                        .await?;
                }

                if let Some(run_id) = run_snapshot {
                    checked(
                        service
                            .from("course_sessions")
                            .delete()
                            .eq("course_run_id", &run_id)
                            .execute()
                            .await?,
                        "cleanup course_sessions",
                    )?;
                    checked(
                        service
                            .from("course_runs")
                            .delete()
                            .eq("id", &run_id)
                            .execute()
                            .await?,
                        "cleanup course_runs",
                    )?;
                }
                if let Some(template_id) = template_snapshot {
                    checked(
                        service
                            .from("course_templates")
                            .delete()
                            .eq("id", &template_id)
                            .execute()
                            .await?,
                        "cleanup course_templates",
                    )?;
                }
                if let Some(org_id) = org_snapshot {
                    checked(
                        service
                            .from("organisations")
                            .delete()
                            .eq("id", &org_id)
                            .execute()
                            .await?,
                        "cleanup organisations",
                    )?;
                }
                Ok(())
            });
        }

        // Own notes and windows start private, including against administrators.
        let body_note = "Fictional private note NEVER IN MANAGEMENT";
        let body = json!({
            "kind": "available",
            "starts_at": "2061-05-01T08:00:00Z",
            "ends_at": "2061-05-01T09:00:00Z",
            "time_zone": "Europe/Berlin",
            "notes": body_note,
            "share_with_management": false,
        });

        checked(
            save_availability(&teacher, &id, &body, 0).await?,
            "Create real private availability",
        )?;
        checked(
            save_availability(&teacher, &id, &body, 0).await?,
            "Identical actual lost-response retry",
        )?;

        let own_rows = checked(
            teacher
                .client
                .from("lecturer_availability")
                .select("id")
                .eq("id", &id)
                .execute()
                .await?,
            "read own lecturer_availability",
        )?;
        assert_eq!(
            own_rows
                .as_array()
                .ok_or_else(|| QaError::new("lecturer_availability must be array"))?
                .len(),
            1
        );

        assert_eq!(
            checked(
                peer.client
                    .from("lecturer_availability")
                    .select("*")
                    .eq("id", &id)
                    .execute()
                    .await?,
                "peer lecturer_availability read",
            )?,
            json!([])
        );
        assert_eq!(
            checked(
                admin
                    .client
                    .from("lecturer_availability")
                    .select("*")
                    .eq("id", &id)
                    .execute()
                    .await?,
                "admin lecturer_availability read",
            )?,
            json!([])
        );

        assert!(
            save_availability(&admin, &id, &body, 1)
                .await?
                .error
                .is_some()
        );

        let shared_args = json!({ "p_from": "2061-05-01", "p_to": "2061-06-01" });
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc("shared_availability", shared_args.clone())
                    .await?,
                "shared_availability before consent",
            )?,
            json!([]),
            "Password-only management has no calendar visibility without explicit consent"
        );

        // password-only authentication alone does not share calendar data; only explicit consent opens the reduced projection.
        fixture.password_only(&admin.client).await?;
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc("shared_availability", shared_args.clone())
                    .await?,
                "shared_availability after passwordOnly check",
            )?,
            json!([])
        );

        let mut shared_body = body.clone();
        shared_body["share_with_management"] = json!(true);
        checked(
            save_availability(&teacher, &id, &shared_body, 1).await?,
            "share availability with management",
        )?;

        let shared = checked(
            admin
                .client
                .rpc("shared_availability", shared_args.clone())
                .await?,
            "shared_availability after consent",
        )?;
        let shared_arr = shared
            .as_array()
            .ok_or_else(|| QaError::new("shared_availability must return array"))?;
        assert_eq!(shared_arr.len(), 1);
        assert_eq!(shared_arr[0]["user_id"], teacher.id);
        assert!(
            shared_arr[0]
                .as_object()
                .is_some_and(|o| !o.contains_key("notes"))
        );
        assert!(!serde_json::to_string(&shared)?.contains(body_note));

        checked(
            save_availability(&teacher, &id, &body, 2).await?,
            "withdraw management share",
        )?;
        assert_eq!(
            checked(
                admin.client.rpc("shared_availability", shared_args).await?,
                "shared_availability after withdrawal",
            )?,
            json!([])
        );

        assert_eq!(
            save_availability(&teacher, &id, &body, 1)
                .await?
                .error_code(),
            Some("40001")
        );

        // Private blocked time must reject the real claim atomically without a partial allocation.
        let interval = json!({
            "starts_at": "2061-05-02T08:00:00Z",
            "ends_at": "2061-05-02T09:00:00Z",
        });
        let mut unavailable_body = body.clone();
        unavailable_body["starts_at"] = interval["starts_at"].clone();
        unavailable_body["ends_at"] = interval["ends_at"].clone();
        unavailable_body["kind"] = json!("unavailable");
        checked(
            save_availability(&teacher, &block, &unavailable_body, 0).await?,
            "save unavailable block",
        )?;

        let job_val = checked(
            admin
                .client
                .rpc(
                    "create_job",
                    json!({
                        "p_payload": {
                            "title": "Fictional blocked-time API course",
                            "customer_name": "Fictional blocked-time API client",
                            "delivery_type": "online",
                            "status": "published",
                            "amount": 100,
                            "total_amount": 100,
                            "currency": "EUR",
                            "rate_unit": "fixed_total",
                            "terms": "Preserved fictional API terms",
                            "requires_contract": false,
                            "sessions": [interval],
                        }
                    }),
                )
                .await?,
            "create_job for blocked-time check",
        )?;
        let job = job_val
            .as_str()
            .ok_or_else(|| QaError::new("create_job must return job UUID string"))?
            .to_owned();
        {
            job_ids.lock().expect("job_ids mutex").push(job.clone());
        }

        let job_row = checked(
            fixture
                .service
                .from("jobs")
                .select("course_run_id,terms_version")
                .eq("id", &job)
                .single()
                .execute()
                .await?,
            "read created job row",
        )?;
        let run_id = job_row["course_run_id"]
            .as_str()
            .map(str::to_owned);
        {
            *run.lock().expect("run mutex") = run_id.clone();
        }
        if let Some(ref run_id_str) = run_id {
            let run_row = checked(
                fixture
                    .service
                    .from("course_runs")
                    .select("template_id,organisation_id")
                    .eq("id", run_id_str)
                    .single()
                    .execute()
                    .await?,
                "read created course_run row",
            )?;
            {
                *template.lock().expect("template mutex") =
                    run_row["template_id"].as_str().map(str::to_owned);
                *organisation.lock().expect("organisation mutex") =
                    run_row["organisation_id"].as_str().map(str::to_owned);
            }
        }

        let claim_args = json!({
            "p_job_id": job,
            "p_idempotency_key": random_uuid(),
            "p_terms_version": job_row["terms_version"],
        });
        assert_eq!(
            checked(
                teacher.client.rpc("claim_job", claim_args.clone()).await?,
                "claim_job against unavailable block",
            )?["status"],
            "conflict"
        );
        assert_eq!(
            checked(
                fixture
                    .service
                    .from("job_claims")
                    .select("id")
                    .eq("job_id", &job)
                    .execute()
                    .await?,
                "verify no partial job_claims row",
            )?,
            json!([])
        );

        checked(
            teacher
                .client
                .rpc(
                    "remove_lecturer_availability",
                    json!({
                        "p_id": block,
                        "p_version": 1,
                    }),
                )
                .await?,
            "remove unavailable block",
        )?;

        let accepted = checked(
            teacher.client.rpc("claim_job", claim_args).await?,
            "claim_job retry after removing block",
        )?;
        assert_eq!(accepted["status"], "confirmed");

        assert_eq!(
            save_availability(&teacher, &random_uuid(), &unavailable_body, 0)
                .await?
                .error_code(),
            Some("23P01")
        );

        let claim_id = accepted["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("accepted claim missing claim_id"))?;
        let sessions = checked(
            fixture
                .service
                .from("assignment_sessions")
                .select("id")
                .eq("claim_id", claim_id)
                .execute()
                .await?,
            "read assignment_sessions for accepted claim",
        )?;
        assert_eq!(
            sessions
                .as_array()
                .ok_or_else(|| QaError::new("assignment_sessions must be array"))?
                .len(),
            1
        );

        assert!(
            teacher
                .client
                .from("lecturer_availability")
                .update(json!({ "user_id": peer.id }))
                .eq("id", &id)
                .execute()
                .await?
                .error
                .is_some()
        );

        // Previously issued tokens must lose access after the account is actually suspended.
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
        assert!(
            teacher
                .client
                .rpc(
                    "my_availability",
                    json!({
                        "p_from": "2061-05-01",
                        "p_to": "2061-06-01",
                    }),
                )
                .await?
                .error
                .is_some()
        );

        println!(
            "PASS: actual Auth/password-only authentication/REST private availability, explicit redacted sharing and withdrawal, version/idempotency/foreign/direct-write boundaries, unavailable claim rollback, removal then confirmed retry, accepted-assignment protection and old-token suspension."
        );
        Ok(())
    })
    .await
    .expect("api_availability failed");
}
