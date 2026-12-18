//! Ported from `scripts/job-briefing-api-check.mjs`.
//! Actual isolated Auth/password-only authentication/REST proof for optional job references and consented contacts.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{ApiResponse, TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

#[tokio::test]
async fn api_job_briefing() {
    if !qa::require_portal_test_mode("api_job_briefing") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let manager = fixture.actor("briefing-manager", "admin").await?;
        let teacher = fixture.actor("briefing-teacher", "lecturer").await?;
        let peer = fixture.actor("briefing-peer", "lecturer").await?;
        let learner = fixture.actor("briefing-learner", "participant").await?;
        let customer = fixture.actor("briefing-client", "client").await?;

        fixture.seed_clean_cv(&teacher.id).await?;
        fixture.seed_active_contract(&teacher.id).await?;

        let users = [
            manager.id.clone(),
            teacher.id.clone(),
            peer.id.clone(),
            learner.id.clone(),
            customer.id.clone(),
        ];
        let jobs = Arc::new(Mutex::new(Vec::<String>::new()));
        let runs = Arc::new(Mutex::new(Vec::<String>::new()));
        let templates = Arc::new(Mutex::new(Vec::<String>::new()));
        let organisations = Arc::new(Mutex::new(Vec::<String>::new()));

        // Only this fixture's jobs, dependent records and fictional people are removed.
        {
            let fixture_cleanup = Arc::clone(&fixture);
            let jobs_c = Arc::clone(&jobs);
            let runs_c = Arc::clone(&runs);
            let templates_c = Arc::clone(&templates);
            let organisations_c = Arc::clone(&organisations);
            let actor_ids = users.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
            fixture.defer(async move {
                let (job_ids, run_ids, template_ids, org_ids) = {
                    (
                        jobs_c.lock().expect("jobs mutex").clone(),
                        runs_c.lock().expect("runs mutex").clone(),
                        templates_c.lock().expect("templates mutex").clone(),
                        organisations_c.lock().expect("organisations mutex").clone(),
                    )
                };
                fixture_cleanup
                    .sql(&format!(
                        "delete
                 from private.job_lifecycle_requests
                 where actor_id in ({actor_ids});
                delete
                from public.notifications
                where user_id in ({actor_ids});"
                    ))
                    .await?;
                if !job_ids.is_empty() {
                    let ids = job_ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
                    fixture_cleanup
                        .sql(&format!(
                            "delete
                     from public.notifications
                     where resource_id in ({ids});
                    delete
                    from private.claim_revenue_ledger
                    where job_id in ({ids});
                    delete
                    from public.chat_members
                    where room_id in (select id from public.chat_rooms where job_id in ({ids}));
                    delete
                    from public.chat_rooms
                    where job_id in ({ids});
                    delete
                    from public.claim_events
                    where claim_id in (select id from public.job_claims where job_id in ({ids}));
                    delete
                    from public.assignment_sessions
                    where claim_id in (select id from public.job_claims where job_id in ({ids}));
                    delete
                    from public.job_claims
                    where job_id in ({ids});
                    delete
                    from public.job_requirements
                    where job_id in ({ids});
                    delete
                    from public.job_sessions
                    where job_id in ({ids});
                    delete
                    from public.jobs
                    where id in ({ids});"
                        ))
                        .await?;
                }
                if !run_ids.is_empty() {
                    let rids = run_ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
                    fixture_cleanup
                        .sql(&format!(
                            "delete
                     from public.course_sessions
                     where course_run_id in ({rids});
                    delete
                    from public.course_runs
                    where id in ({rids});"
                        ))
                        .await?;
                }
                if !template_ids.is_empty() {
                    let refs: Vec<&str> = template_ids.iter().map(String::as_str).collect();
                    checked(
                        fixture_cleanup
                            .service
                            .from("course_templates")
                            .delete()
                            .in_list("id", &refs)
                            .execute()
                            .await?,
                        "Delete fixture course templates",
                    )?;
                }
                if !org_ids.is_empty() {
                    let refs: Vec<&str> = org_ids.iter().map(String::as_str).collect();
                    checked(
                        fixture_cleanup
                            .service
                            .from("organisations")
                            .delete()
                            .in_list("id", &refs)
                            .execute()
                            .await?,
                        "Delete fixture organisations",
                    )?;
                }
                Ok(())
            });
        }

        fixture.password_only(&manager.client).await?;

        let initial_policy = checked(
            manager.client.rpc_empty("assignment_customer_settings").await?,
            "read assignment_customer_settings",
        )?;
        assert_eq!(initial_policy["mode"], "scheduled");
        assert_eq!(initial_policy["lead_hours"], 168);
        let initial_lead_hours = initial_policy["lead_hours"]
            .as_i64()
            .ok_or_else(|| QaError::new("lead_hours must be integer"))?;
        let initial_revision = initial_policy["revision"]
            .as_i64()
            .ok_or_else(|| QaError::new("revision must be integer"))?;

        let save_policy = |mode: &str, revision: i64, who: &TestActor| {
            let client = who.client.clone();
            let args = json!({
                "p_mode": mode,
                "p_lead_hours": initial_lead_hours,
                "p_expected_revision": revision,
            });
            async move { client.rpc("save_assignment_customer_settings", args).await }
        };

        {
            let fixture_cleanup = Arc::clone(&fixture);
            let target_rev = initial_revision + 1;
            fixture.defer(async move {
                // Restore only our fixture's unfinished settings transition.
                fixture_cleanup
                    .sql(&format!(
                        "update private.assignment_customer_policy
                set mode='scheduled', revision=revision+1
                where mode='on_confirmation' and revision={target_rev}"
                    ))
                    .await?;
                Ok(())
            });
        }

        assert_eq!(
            teacher
                .client
                .rpc_empty("assignment_customer_settings")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            save_policy("on_confirmation", initial_revision, &teacher)
                .await?
                .error_code(),
            Some("42501")
        );

        // Existing atomic job creation is unchanged; optional information is added to its detail page.
        let create = |day: &str| {
            let mgr = manager.clone();
            let svc = fixture.service.clone();
            let jobs_c = Arc::clone(&jobs);
            let runs_c = Arc::clone(&runs);
            let templates_c = Arc::clone(&templates);
            let orgs_c = Arc::clone(&organisations);
            let day = day.to_owned();
            async move {
                let id_val = checked(
                    mgr.client
                        .rpc(
                            "create_job",
                            json!({
                                "p_payload": {
                                    "title": "Fictional optional job information",
                                    "customer_name": "Fictional briefing customer",
                                    "description": "Independent fictional assignment",
                                    "delivery_type": "online",
                                    "status": "published",
                                    "amount": 100,
                                    "total_amount": 100,
                                    "currency": "EUR",
                                    "rate_unit": "fixed_total",
                                    "terms": "Immutable accepted fictional terms",
                                    "requires_contract": false,
                                    "sessions": [
                                        {
                                            "starts_at": format!("2052-01-{day}T08:00:00Z"),
                                            "ends_at": format!("2052-01-{day}T09:00:00Z"),
                                        }
                                    ],
                                }
                            }),
                        )
                        .await?,
                    "create_job",
                )?;
                let id = id_val
                    .as_str()
                    .ok_or_else(|| QaError::new("create_job returned non-string id"))?
                    .to_owned();
                jobs_c.lock().expect("jobs mutex").push(id.clone());

                let job_row = checked(
                    svc.from("jobs")
                        .select("course_run_id")
                        .eq("id", &id)
                        .single()
                        .execute()
                        .await?,
                    "read created job course_run_id",
                )?;
                let run_id = job_row["course_run_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("job missing course_run_id"))?
                    .to_owned();
                runs_c.lock().expect("runs mutex").push(run_id.clone());

                let run_row = checked(
                    svc.from("course_runs")
                        .select("template_id,organisation_id")
                        .eq("id", &run_id)
                        .single()
                        .execute()
                        .await?,
                    "read created course_run metadata",
                )?;
                templates_c.lock().expect("templates mutex").push(
                    run_row["template_id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("course_run missing template_id"))?
                        .to_owned(),
                );
                orgs_c.lock().expect("organisations mutex").push(
                    run_row["organisation_id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("course_run missing organisation_id"))?
                        .to_owned(),
                );
                Ok::<String, QaError>(id)
            }
        };

        let job = create("10").await?;
        let read = |who: &TestActor| {
            let client = who.client.clone();
            let job_id = job.clone();
            async move {
                checked(
                    client
                        .rpc("job_briefing", json!({ "p_job_id": job_id }))
                        .await?,
                    "read job_briefing",
                )
            }
        };
        let save = |payload: &Value,
                    version: i64,
                    request: &str,
                    target: &str,
                    who: &TestActor| {
            let client = who.client.clone();
            let args = json!({
                "p_job_id": target,
                "p_expected_version": version,
                "p_request_id": request,
                "p_payload": payload,
            });
            async move { client.rpc("save_job_briefing", args).await }
        };

        let initial = read(&teacher).await?;
        assert_eq!(initial["version"], 0);
        assert_eq!(initial["reference_url"], "");
        assert_eq!(initial["contact_email"], "");
        assert_eq!(initial["has_contact"], false);

        let details = json!({
            "reference_url": "https://example.invalid/assignments/course?cohort=one",
            "reference_label": "Original assignment",
            "reference_description": "Teaching according to this external brief. <script>literal text</script>",
            "contact_name": "Fictional course coordination",
            "contact_email": "coordination@example.invalid",
            "contact_phone": "+49 (0) 40 123-456",
            "contact_description": "Organisational questions only.",
            "contact_visibility": "after_claim",
        });

        assert_eq!(
            save(&details, 0, &random_uuid(), &job, &peer)
                .await?
                .error_code(),
            Some("42501")
        );
        for who in [&learner, &customer] {
            assert_eq!(
                who.client
                    .rpc("job_briefing", json!({ "p_job_id": job }))
                    .await?
                    .error_code(),
                Some("42501")
            );
        }

        let anonymous = fixture.anon_client()?;
        assert!(
            anonymous
                .rpc("job_briefing", json!({ "p_job_id": job }))
                .await?
                .error
                .is_some()
        );

        let request = random_uuid();
        let saved = checked(
            save(&details, 0, &request, &job, &manager).await?,
            "save job briefing",
        )?;
        assert_eq!(saved["version"], 1);
        assert_eq!(saved["contact_visible"], true);
        assert_eq!(saved["contact_email"], details["contact_email"]);

        let mut retry_set = tokio::task::JoinSet::new();
        for _ in 0..8 {
            let fut = save(&details, 0, &request, &job, &manager);
            retry_set.spawn(fut);
        }
        while let Some(res) = retry_set.join_next().await {
            let resp: ApiResponse<Value> =
                res.map_err(|e| QaError::new(format!("retry task failed: {e}")))??;
            let retry_val = checked(resp, "idempotent save_job_briefing retry")?;
            assert_eq!(retry_val["version"], 1);
        }

        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*)
                 from public.audit_events
                 where action ='job.briefing.saved' and resource_id={}",
                    q(&job)
                ))
                .await?,
            "1"
        );

        let mut changed_retry = details.clone();
        changed_retry["contact_name"] = json!("Changed retry");
        assert_eq!(
            save(&changed_retry, 0, &request, &job, &manager)
                .await?
                .error_code(),
            Some("22023")
        );
        assert_eq!(
            save(&details, 1, &request, &job, &manager)
                .await?
                .error_code(),
            Some("22023")
        );

        let before_claim = read(&teacher).await?;
        assert_eq!(before_claim["reference_url"], "");
        assert_eq!(before_claim["reference_description"], "");
        assert_eq!(before_claim["has_contact"], false);
        assert_eq!(before_claim["contact_visible"], false);
        for key in [
            "contact_name",
            "contact_email",
            "contact_phone",
            "contact_description",
        ] {
            assert_eq!(before_claim[key], "");
        }
        assert_eq!(
            checked(
                teacher
                    .client
                    .from("jobs")
                    .select("*")
                    .eq("id", &job)
                    .execute()
                    .await?,
                "teacher direct jobs read",
            )?,
            json!([])
        );

        let invalid_patches = [
            json!({ "reference_url": "javascript:alert(1)" }),
            json!({ "reference_url": "https://user:password@example.invalid/x" }),
            json!({ "reference_url": "https://example.invalid/\nInjected" }),
            json!({ "reference_url": "https:///missing-host" }),
            json!({ "reference_url": "https://[:::]/brief" }),
            json!({ "reference_url": "https://example.invalid/a\\b" }),
            json!({ "reference_url": "https://999.999.999.999/brief" }),
            json!({ "reference_url": "https://example.invalid/a\u{FEFF}b" }),
            json!({ "contact_email": "name\u{FEFF}@example.invalid" }),
            json!({ "contact_email": "bad@example.invalid\r\nHeader: value" }),
            json!({ "contact_phone": "123\n456" }),
            json!({ "contact_name": "x".repeat(121) }),
            json!({ "reference_description": "x".repeat(4001) }),
            json!({ "contact_visibility": "public" }),
            json!({ "actor_id": teacher.id }),
            json!({ "contact_email": Value::Null }),
        ];
        for patch in invalid_patches {
            let mut merged = details.clone();
            if let (Some(base), Some(ext)) = (merged.as_object_mut(), patch.as_object()) {
                for (k, v) in ext {
                    base.insert(k.clone(), v.clone());
                }
            }
            assert_eq!(
                save(&merged, 1, &random_uuid(), &job, &manager)
                    .await?
                    .error_code(),
                Some("22023")
            );
        }

        assert_eq!(read(&manager).await?["version"], 1);

        let mut offer_viewers = details.clone();
        offer_viewers["contact_visibility"] = json!("offer_viewers");
        checked(
            save(&offer_viewers, 1, &random_uuid(), &job, &manager).await?,
            "save offer_viewers visibility",
        )?;
        assert_eq!(read(&peer).await?["contact_email"], "");

        checked(
            save(&details, 2, &random_uuid(), &job, &manager).await?,
            "restore after_claim visibility",
        )?;

        let mut race1 = details.clone();
        race1["reference_label"] = json!("First");
        let mut race2 = details.clone();
        race2["reference_label"] = json!("Second");
        let (r1, r2) = tokio::join!(
            save(&race1, 3, &random_uuid(), &job, &manager),
            save(&race2, 3, &random_uuid(), &job, &manager),
        );
        let race = [r1?, r2?];
        assert_eq!(race.iter().filter(|r| r.error.is_none()).count(), 1);
        assert_eq!(
            race.iter()
                .filter(|r| r.error_code() == Some("40001"))
                .count(),
            1
        );

        let offers = checked(
            teacher.client.rpc_empty("job_offers").await?,
            "read job_offers",
        )?;
        let quote = offers
            .as_array()
            .and_then(|arr| arr.iter().find(|row| row.get("id").and_then(Value::as_str) == Some(&job)))
            .ok_or_else(|| QaError::new("expected job in job_offers"))?;
        let claimed = checked(
            teacher
                .client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": job,
                        "p_idempotency_key": random_uuid(),
                        "p_terms_version": quote["terms_version"],
                    }),
                )
                .await?,
            "claim_job",
        )?;
        assert_eq!(claimed["status"], "confirmed");
        assert_eq!(read(&teacher).await?["contact_email"], "");
        assert_eq!(read(&teacher).await?["reference_url"], "");

        let policy = checked(
            save_policy("on_confirmation", initial_revision, &manager).await?,
            "save on_confirmation policy",
        )?;
        let policy_rev = policy["revision"]
            .as_i64()
            .ok_or_else(|| QaError::new("policy revision missing"))?;
        assert_eq!(policy_rev, initial_revision + 1);
        assert_eq!(
            save_policy("management_only", initial_revision, &manager)
                .await?
                .error_code(),
            Some("40001")
        );
        assert_eq!(
            read(&teacher).await?["contact_email"],
            details["contact_email"]
        );
        assert_eq!(
            read(&teacher).await?["reference_url"],
            details["reference_url"]
        );

        let claim_id = claimed["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("claim_id missing"))?
            .to_owned();
        let snapshot = || {
            let svc = fixture.service.clone();
            let cid = claim_id.clone();
            async move {
                checked(
                    svc.from("job_claims")
                        .select("amount,total_amount,currency,rate_unit,terms,terms_version")
                        .eq("id", &cid)
                        .single()
                        .execute()
                        .await?,
                    "read claim snapshot",
                )
            }
        };
        let accepted = snapshot().await?;
        let mut updated_phone = details.clone();
        updated_phone["contact_phone"] = json!("+49 40 654321");
        checked(
            save(&updated_phone, 4, &random_uuid(), &job, &manager).await?,
            "update contact phone",
        )?;
        assert_eq!(snapshot().await?, accepted);
        assert_eq!(read(&teacher).await?["contact_phone"], "+49 40 654321");

        // Existing claims do not preserve staff contacts after the current role is revoked.
        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &teacher.id)
                .execute()
                .await?,
            "delete teacher role",
        )?;
        checked(
            fixture
                .service
                .from("user_roles")
                .insert(json!({ "user_id": teacher.id, "role": "guest" }))
                .execute()
                .await?,
            "assign guest role",
        )?;
        assert_eq!(
            teacher
                .client
                .rpc("job_briefing", json!({ "p_job_id": job }))
                .await?
                .error_code(),
            Some("42501")
        );
        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &teacher.id)
                .execute()
                .await?,
            "delete guest role",
        )?;
        checked(
            fixture
                .service
                .from("user_roles")
                .insert(json!({ "user_id": teacher.id, "role": "lecturer" }))
                .execute()
                .await?,
            "restore lecturer role",
        )?;
        assert_eq!(read(&teacher).await?["contact_visible"], true);

        checked(
            teacher
                .client
                .rpc(
                    "cancel_job_assignment",
                    json!({
                        "p_claim_id": claim_id,
                        "p_reason": "Fictional cancellation privacy check",
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "cancel_job_assignment",
        )?;
        assert_eq!(read(&teacher).await?["contact_visible"], false);
        assert_eq!(read(&teacher).await?["contact_email"], "");
        assert_eq!(snapshot().await?, accepted);

        checked(
            save_policy("scheduled", policy_rev, &manager).await?,
            "restore scheduled policy",
        )?;

        let archived = create("12").await?;
        let lifecycle = checked(
            manager
                .client
                .rpc("job_lifecycle", json!({ "p_job_id": archived }))
                .await?,
            "read job_lifecycle",
        )?;
        checked(
            manager
                .client
                .rpc(
                    "manage_job_offer",
                    json!({
                        "p_job_id": archived,
                        "p_action": "archived",
                        "p_expected_version": lifecycle["version"],
                        "p_request_id": random_uuid(),
                        "p_payload": {},
                    }),
                )
                .await?,
            "archive job offer",
        )?;
        assert!(
            save(&details, 0, &random_uuid(), &archived, &manager)
                .await?
                .error
                .is_some()
        );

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
                .rpc("job_briefing", json!({ "p_job_id": job }))
                .await?
                .error_code(),
            Some("42501")
        );

        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &manager.id)
                .execute()
                .await?,
            "remove manager role",
        )?;
        assert_eq!(
            save(&details, 5, &random_uuid(), &job, &manager)
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS actual Auth/password-only authentication/REST optional job briefing: exact references, strict validation, policy-scoped contacts and references, claim/cancellation revocation, immutable accepted fees, retries/CAS races, archive and current-role boundaries."
        );
        Ok(())
    })
    .await
    .expect("api_job_briefing failed");
}
