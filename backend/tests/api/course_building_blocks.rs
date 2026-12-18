//! Ported from `scripts/course-building-blocks-api-check.mjs`.
//! Real Auth/HTTP checks for course templates with source provenance and jobs planned from them.
//! Separate fictional identities verify actual API results and denied access; responses are not browser mocks.

use crate::qa;
use crate::qa::api::{checked, with_api_fixture};
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::q;
use crate::qa::util::QaError;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct BuildingBlocksCleanup {
    runs: Vec<String>,
    templates: Vec<String>,
    orgs: Vec<String>,
}

fn required_str<'a>(val: &'a Value, label: &str) -> Result<&'a str, QaError> {
    val.as_str()
        .ok_or_else(|| QaError::new(format!("{label}: expected string, got {val}")))
}

fn join_quoted(ids: &[String]) -> String {
    ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",")
}

/// Creates controlled fictional session intervals to test whole-block offers.
fn build_sessions(offset: u32) -> Value {
    let items: Vec<Value> = [0_u32, 1]
        .into_iter()
        .map(|day| {
            let d = format!("{:02}", 6 + offset + day);
            json!({
                "starts_at": format!("2037-07-{d}T08:00:00Z"),
                "ends_at": format!("2037-07-{d}T14:00:00Z"),
            })
        })
        .collect();
    Value::Array(items)
}

/// Plans the concrete run with controlled dates from the selected course template.
fn run_payload(template: &str, org: &str, offset: u32) -> Value {
    json!({
        "template_id": template,
        "organisation_id": org,
        "time_zone": "Europe/Berlin",
        "delivery_type": "online",
        "venue": "Fictional course building-block access",
        "published": false,
        "sessions": build_sessions(offset),
    })
}

/// Binds the fee draft to the source revision already read; gross and net stay explicit variants.
fn fee_payload(revision: &Value, gross: bool) -> Value {
    if gross {
        json!({
            "source_revision": revision,
            "gross_amount": 100.01,
            "gross_total_amount": 200.02,
            "currency": "EUR",
            "rate_unit": "per_day",
            "terms": "Fictional run-backed complete teaching assignment",
            "requires_contract": false,
            "status": "published",
        })
    } else {
        json!({
            "source_revision": revision,
            "amount": 50,
            "total_amount": 100,
            "currency": "EUR",
            "rate_unit": "per_day",
            "terms": "Fictional run-backed complete teaching assignment",
            "requires_contract": false,
            "status": "published",
        })
    }
}

#[tokio::test]
async fn api_course_building_blocks() {
    if !qa::require_portal_test_mode("api_course_building_blocks") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let admin = fixture.actor("course-admin", "admin").await?;
        let manager = fixture.actor("course-manager", "management").await?;
        let teacher = fixture.actor("course-teacher", "lecturer").await?;
        let learner = fixture.actor("course-participant", "participant").await?;
        let client = fixture.actor("course-client", "client").await?;

        fixture.seed_clean_cv(&teacher.id).await?;
        fixture.seed_active_contract(&teacher.id).await?;

        let cleanup = Arc::new(Mutex::new(BuildingBlocksCleanup::default()));
        // Cleanup is scoped to the IDs created below; canonical catalogue rows and
        // unrelated fixtures are retained. Auth deletion follows dependency cleanup.
        {
            let fixture_ref = Arc::clone(&fixture);
            let cleanup = Arc::clone(&cleanup);
            let teacher_id = teacher.id.clone();
            fixture.defer(async move {
                let state = {
                    let mut guard = cleanup.lock().expect("cleanup mutex");
                    std::mem::take(&mut *guard)
                };
                if !state.runs.is_empty() {
                    let owned = join_quoted(&state.runs);
                    fixture_ref
                        .sql(&format!(
                            "
   delete from private.claim_revenue_ledger where job_id in(select id from public.jobs where course_run_id in({owned}));
   delete from public.assignment_sessions where claim_id in(select c.id from public.job_claims c join public.jobs j on j.id=c.job_id where j.course_run_id in({owned}));
   delete from public.claim_events where claim_id in(select c.id from public.job_claims c join public.jobs j on j.id=c.job_id where j.course_run_id in({owned}));
   delete from public.notifications where user_id={};
   delete from public.chat_members where room_id in(select r.id from public.chat_rooms r join public.jobs j on j.id=r.job_id where j.course_run_id in({owned}));
   delete from public.chat_rooms where job_id in(select id from public.jobs where course_run_id in({owned}));
   delete from public.job_claims where job_id in(select id from public.jobs where course_run_id in({owned}));
   delete from private.course_run_job_requests where course_run_id in({owned});
   delete from private.client_course_requests where job_id in(select id from public.jobs where course_run_id in({owned}));
   delete from private.job_commission_offers where job_id in(select id from public.jobs where course_run_id in({owned}));
   delete from public.job_requirements where job_id in(select id from public.jobs where course_run_id in({owned}));
   delete from public.job_sessions where job_id in(select id from public.jobs where course_run_id in({owned}));
   delete from public.jobs where course_run_id in({owned});
   delete from public.course_enrolments where course_run_id in({owned});
   delete from public.course_sessions where course_run_id in({owned});
   delete from public.course_runs where id in({owned});",
                            q(&teacher_id),
                        ))
                        .await?;
                }
                if !state.templates.is_empty() {
                    let tpls = join_quoted(&state.templates);
                    fixture_ref
                        .sql(&format!(
                            "delete from public.course_template_topics where template_id in({tpls});delete from public.course_templates where id in({tpls});"
                        ))
                        .await?;
                }
                if !state.orgs.is_empty() {
                    let orgs_q = join_quoted(&state.orgs);
                    fixture_ref
                        .sql(&format!(
                            "delete from private.company_premium_audit where organisation_id in({orgs_q});delete from public.client_organisation_memberships where organisation_id in({orgs_q});delete from public.organisation_private_details where organisation_id in({orgs_q});delete from public.organisations where id in({orgs_q});"
                        ))
                        .await?;
                }
                Ok(())
            });
        }

        let catalogue_val = checked(
            manager
                .client
                .from("building_blocks")
                .select("id,code,default_template_id,building_block_sources(*)")
                .order("code", true)
                .execute()
                .await?,
            "Read building_blocks catalogue",
        )?;
        let catalogue = catalogue_val
            .as_array()
            .ok_or_else(|| QaError::new("building_blocks must return array"))?;
        assert_eq!(catalogue.len(), 22);
        let all_sources_count: usize = catalogue
            .iter()
            .filter_map(|row| row["building_block_sources"].as_array())
            .map(Vec::len)
            .sum();
        assert_eq!(all_sources_count, 24);

        let block = catalogue
            .iter()
            .find(|row| row["code"].as_str() == Some("LPC3"))
            .ok_or_else(|| QaError::new("LPC3 block missing"))?;
        let block_id = required_str(&block["id"], "block.id")?.to_owned();
        let block_default_template_id =
            required_str(&block["default_template_id"], "block.default_template_id")?.to_owned();
        let block_sources = block["building_block_sources"]
            .as_array()
            .ok_or_else(|| QaError::new("block.building_block_sources missing"))?;
        let primary = block_sources
            .iter()
            .find(|row| row["is_primary"].as_bool() == Some(true))
            .ok_or_else(|| QaError::new("primary building_block_source missing"))?;
        let primary_id = required_str(&primary["id"], "primary.id")?.to_owned();
        assert_eq!(
            primary["file_name"].as_str(),
            Some("Bausteinbeschreibung-LPIC3.pdf")
        );

        assert_eq!(
            checked(
                teacher
                    .client
                    .from("building_blocks")
                    .select("id")
                    .execute()
                    .await?,
                "Teacher building_blocks check",
            )?,
            json!([]),
            "Lecturers without a readable course or offer cannot browse the source library"
        );
        assert_eq!(
            checked(
                client
                    .client
                    .from("building_blocks")
                    .select("id")
                    .execute()
                    .await?,
                "Client building_blocks check",
            )?,
            json!([]),
            "An unlinked client sees no building blocks"
        );
        assert_eq!(
            learner
                .client
                .from("building_blocks")
                .select("id")
                .execute()
                .await?
                .error_code(),
            Some("42501"),
            "Unenrolled participants cannot read the operational building-block catalogue"
        );
        assert!(
            admin
                .client
                .rpc(
                    "course_run_job_defaults",
                    json!({ "p_course_run_id": qa::util::random_uuid() }),
                )
                .await?
                .error
                .is_some()
        );

        fixture.password_only(&admin.client).await?;
        fixture.password_only(&manager.client).await?;

        let template_payload = json!({
            "title": "Fictional ordinary authoring template",
            "topic_ids": [],
        });
        let unauthorized_template = teacher
            .client
            .rpc(
                "save_course_template",
                json!({ "p_id": null, "p_payload": template_payload }),
            )
            .await?;
        assert_eq!(unauthorized_template.status, 403);

        let authored_val = checked(
            admin
                .client
                .rpc(
                    "save_course_template",
                    json!({ "p_id": null, "p_payload": template_payload }),
                )
                .await?,
            "Save authored course template",
        )?;
        let authored = required_str(&authored_val, "authored template id")?.to_owned();
        cleanup
            .lock()
            .expect("cleanup mutex")
            .templates
            .push(authored);
        assert_lms_response("save_course_template", &authored_val)?;

        checked(
            admin
                .client
                .rpc(
                    "save_lecturer_compensation",
                    json!({
                        "p_user_id": teacher.id,
                        "p_mode": "percent",
                        "p_percent": 31,
                        "p_daily_rate": 200,
                        "p_currency": "EUR",
                        "p_expected_version": 1,
                    }),
                )
                .await?,
            "Set fictional course-building-block lecturer quote",
        )?;

        let org_val = checked(
            admin
                .client
                .rpc(
                    "save_organisation",
                    json!({
                        "p_id": null,
                        "p_payload": {
                            "name": format!("Fictional course building-block API {}", qa::util::random_uuid()),
                            "time_zone": "Europe/Berlin",
                        },
                    }),
                )
                .await?,
            "Save fixture organisation",
        )?;
        let org = required_str(&org_val, "org id")?.to_owned();
        cleanup.lock().expect("cleanup mutex").orgs.push(org.clone());

        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": client.id,
                        "p_organisation_id": org,
                        "p_remove": false,
                    }),
                )
                .await?,
            "Link client to organisation",
        )?;
        fixture
            .enable_premium_and_link_participant(&admin, &client, &learner, &org)
            .await?;

        let template_val = checked(
            admin
                .client
                .rpc(
                    "duplicate_course_template",
                    json!({
                        "p_id": block_default_template_id,
                        "p_title": format!("Fictional course building-block API {}", qa::util::random_uuid()),
                    }),
                )
                .await?,
            "Duplicate default block template",
        )?;
        let template = required_str(&template_val, "template id")?.to_owned();
        cleanup
            .lock()
            .expect("cleanup mutex")
            .templates
            .push(template.clone());

        let create_run = |offset: u32| {
            let admin_client = admin.client.clone();
            let template_c = template.clone();
            let org_c = org.clone();
            let cleanup_c = Arc::clone(&cleanup);
            async move {
                let id_val = checked(
                    admin_client
                        .rpc(
                            "save_course_run",
                            json!({
                                "p_id": null,
                                "p_payload": run_payload(&template_c, &org_c, offset),
                            }),
                        )
                        .await?,
                    "Save course run",
                )?;
                let id = required_str(&id_val, "course run id")?.to_owned();
                cleanup_c.lock().expect("cleanup mutex").runs.push(id.clone());
                Ok::<String, QaError>(id)
            }
        };

        let run = create_run(0).await?;
        let before = checked(
            admin
                .client
                .rpc("course_run_job_defaults", json!({ "p_course_run_id": run }))
                .await?,
            "Read initial course_run_job_defaults",
        )?;

        checked(
            admin
                .client
                .rpc(
                    "save_course_run",
                    json!({
                        "p_id": run,
                        "p_payload": run_payload(&template, &org, 1),
                    }),
                )
                .await?,
            "Update course run sessions",
        )?;

        let stale = admin
            .client
            .rpc(
                "create_course_run_job",
                json!({
                    "p_course_run_id": run,
                    "p_payload": fee_payload(&before["source_revision"], true),
                    "p_client_id": qa::util::random_uuid(),
                }),
            )
            .await?;
        assert_eq!(stale.status, 400);
        let stale_err = stale
            .error
            .as_ref()
            .ok_or_else(|| QaError::new("Expected stale source_revision error"))?;
        assert!(
            stale_err.message.contains("course_run_source_changed"),
            "unexpected stale error message: {}",
            stale_err.message
        );
        let jobs_after_stale = checked(
            fixture
                .service
                .from("jobs")
                .select("id")
                .eq("course_run_id", &run)
                .execute()
                .await?,
            "Check no jobs created on stale revision",
        )?;
        assert_eq!(jobs_after_stale.as_array().map_or(0, Vec::len), 0);

        let preview = checked(
            admin
                .client
                .rpc("course_run_job_defaults", json!({ "p_course_run_id": run }))
                .await?,
            "Read refreshed course_run_job_defaults",
        )?;
        assert_lms_response("course_run_job_defaults", &preview)?;
        assert_eq!(
            preview["building_block_source_id"].as_str(),
            Some(primary_id.as_str())
        );
        assert_ne!(before["source_revision"], preview["source_revision"]);

        assert!(
            teacher
                .client
                .rpc(
                    "create_course_run_job",
                    json!({
                        "p_course_run_id": run,
                        "p_payload": fee_payload(&preview["source_revision"], true),
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?
                .error
                .is_some()
        );
        let mut with_empty_sessions = fee_payload(&preview["source_revision"], true);
        with_empty_sessions["sessions"] = json!([]);
        assert!(
            admin
                .client
                .rpc(
                    "create_course_run_job",
                    json!({
                        "p_course_run_id": run,
                        "p_payload": with_empty_sessions,
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?
                .error
                .is_some()
        );

        let request = qa::util::random_uuid();
        let payload = fee_payload(&preview["source_revision"], true);
        let job_val = checked(
            admin
                .client
                .rpc(
                    "create_course_run_job",
                    json!({
                        "p_course_run_id": run,
                        "p_payload": payload,
                        "p_client_id": request,
                    }),
                )
                .await?,
            "Create course_run_job",
        )?;
        let job = required_str(&job_val, "job id")?.to_owned();
        assert_lms_response("create_course_run_job", &job_val)?;
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc(
                        "create_course_run_job",
                        json!({
                            "p_course_run_id": run,
                            "p_payload": payload,
                            "p_client_id": request,
                        }),
                    )
                    .await?,
                "Idempotent create_course_run_job retry",
            )?,
            job_val
        );

        let mut optional_payload = payload.clone();
        if let Some(obj) = optional_payload.as_object_mut() {
            obj.remove("terms");
        }
        let another = checked(
            admin
                .client
                .rpc(
                    "create_course_run_job",
                    json!({
                        "p_course_run_id": run,
                        "p_payload": optional_payload,
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?,
            "Create second job without terms",
        )?;
        assert_ne!(another, job_val);

        let offers = checked(teacher.client.rpc_empty("job_offers").await?, "Read job_offers")?;
        let quote = offers
            .as_array()
            .and_then(|arr| arr.iter().find(|row| row["id"].as_str() == Some(&job)))
            .ok_or_else(|| {
                QaError::new("Published offer is available through the scoped lecturer API")
            })?;
        assert_eq!(
            quote["customer_name"].as_str(),
            Some(""),
            "Customer identity stays hidden before its reveal window"
        );
        assert!(
            quote.get("course_run_id").is_none(),
            "Hidden course linkage is omitted"
        );
        assert_eq!(quote["amount"].as_f64(), Some(31.0));
        assert_eq!(quote["total_amount"].as_f64(), Some(62.01));
        let quote_sessions = quote["job_sessions"]
            .as_array()
            .ok_or_else(|| QaError::new("quote.job_sessions missing"))?;
        assert_eq!(quote_sessions.len(), 2);
        let session_has_course_id: Vec<bool> = quote_sessions
            .iter()
            .map(|row| row.get("course_session_id").is_some())
            .collect();
        assert_eq!(session_has_course_id, vec![false, false]);
        let quote_json = serde_json::to_string(quote)?;
        assert!(!quote_json.contains("gross_amount"));
        assert!(!quote_json.contains("platform_percent"));

        let source = checked(
            teacher
                .client
                .rpc("job_building_block_reference", json!({ "p_job_id": job }))
                .await?,
            "Read job_building_block_reference",
        )?;
        assert_lms_response("job_building_block_reference", &source)?;
        assert_eq!(source["source_id"].as_str(), Some(primary_id.as_str()));
        assert_eq!(
            checked(
                teacher
                    .client
                    .from("building_blocks")
                    .select("id")
                    .execute()
                    .await?,
                "Teacher scoped building_blocks after offer",
            )?,
            json!([{ "id": block_id }]),
            "Only the source linked to the readable teaching offer becomes available"
        );
        assert!(
            learner
                .client
                .rpc("job_building_block_reference", json!({ "p_job_id": job }))
                .await?
                .error
                .is_some()
        );

        let requests = checked(
            client.client.rpc_empty("client_requests").await?,
            "Read client_requests",
        )?;
        let req_row = requests
            .as_array()
            .and_then(|arr| arr.iter().find(|row| row["job_id"].as_str() == Some(&job)))
            .ok_or_else(|| QaError::new("Job missing from client_requests"))?;
        assert_eq!(req_row["gross_total_amount"].as_f64(), Some(200.02));

        let manager_run = create_run(5).await?;
        let manager_preview = checked(
            manager
                .client
                .rpc(
                    "course_run_job_defaults",
                    json!({ "p_course_run_id": manager_run }),
                )
                .await?,
            "Read manager course_run_job_defaults",
        )?;
        assert!(
            manager
                .client
                .rpc(
                    "create_course_run_job",
                    json!({
                        "p_course_run_id": manager_run,
                        "p_payload": fee_payload(&manager_preview["source_revision"], true),
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?
                .error
                .is_some()
        );
        let manager_job_val = checked(
            manager
                .client
                .rpc(
                    "create_course_run_job",
                    json!({
                        "p_course_run_id": manager_run,
                        "p_payload": fee_payload(&manager_preview["source_revision"], false),
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?,
            "Manager creates legacy net job",
        )?;
        let manager_job = required_str(&manager_job_val, "manager_job id")?.to_owned();

        let report = checked(
            admin.client.rpc_empty("commission_report").await?,
            "Read commission_report",
        )?;
        let legacy = report
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|row| row["job_id"].as_str() == Some(&manager_job))
            })
            .ok_or_else(|| QaError::new("manager_job missing from commission_report"))?;
        assert_eq!(legacy["pricing_model"], "legacy_net");
        assert_eq!(legacy["gross_total_amount"], Value::Null);
        let client_requests_after_mgr = checked(
            client.client.rpc_empty("client_requests").await?,
            "Read client_requests after manager_job",
        )?;
        assert!(
            !client_requests_after_mgr
                .as_array()
                .is_some_and(|arr| arr.iter().any(|row| row["job_id"].as_str() == Some(&manager_job)))
        );

        let race_run = create_run(10).await?;
        let race_preview = checked(
            admin
                .client
                .rpc(
                    "course_run_job_defaults",
                    json!({ "p_course_run_id": race_run }),
                )
                .await?,
            "Read race_run defaults",
        )?;
        let draft_run = create_run(12).await?;
        let draft_source = checked(
            admin
                .client
                .rpc(
                    "course_run_job_defaults",
                    json!({ "p_course_run_id": draft_run }),
                )
                .await?,
            "Read draft_run defaults",
        )?;
        let mut draft_payload = fee_payload(&draft_source["source_revision"], true);
        draft_payload["status"] = json!("draft");
        let draft_args = json!({
            "p_course_run_id": draft_run,
            "p_payload": draft_payload,
            "p_client_id": qa::util::random_uuid(),
        });
        let active_draft_val = checked(
            admin
                .client
                .rpc("create_course_run_job", draft_args.clone())
                .await?,
            "Create draft course_run_job",
        )?;
        let active_draft = required_str(&active_draft_val, "active_draft id")?.to_owned();
        assert_eq!(
            checked(
                admin.client.rpc("create_course_run_job", draft_args).await?,
                "Idempotent draft retry",
            )?,
            active_draft_val
        );

        let preview_args = json!({ "p_job_id": active_draft });
        let publication_preview = checked(
            admin
                .client
                .rpc("course_offer_publication_preview", preview_args)
                .await?,
            "Read course_offer_publication_preview (POST)",
        )?;
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc_get(
                        "course_offer_publication_preview",
                        &[("p_job_id", &active_draft)],
                    )
                    .await?,
                "Read course_offer_publication_preview (GET)",
            )?,
            publication_preview
        );
        assert_eq!(publication_preview["audience"], "marketplace");
        assert_eq!(publication_preview["billable"], true);

        let forbidden_preview = teacher
            .client
            .rpc_get(
                "course_offer_publication_preview",
                &[("p_job_id", &active_draft)],
            )
            .await?;
        assert_eq!(forbidden_preview.status, 403);
        assert_eq!(forbidden_preview.error_code(), Some("42501"));

        let mut dup_draft_payload = fee_payload(&draft_source["source_revision"], false);
        dup_draft_payload["status"] = json!("draft");
        let duplicate_draft = manager
            .client
            .rpc(
                "create_course_run_job",
                json!({
                    "p_course_run_id": draft_run,
                    "p_payload": dup_draft_payload,
                    "p_client_id": qa::util::random_uuid(),
                }),
            )
            .await?;
        assert_eq!(duplicate_draft.status, 409);
        let dup_err = duplicate_draft
            .error
            .as_ref()
            .ok_or_else(|| QaError::new("Expected duplicate draft 409 error"))?;
        assert_eq!(dup_err.message, "course_run_draft_exists");
        assert_eq!(dup_err.details.as_deref(), Some(active_draft.as_str()));

        // Real simultaneous publication requests use the same source revision; sequential calls would not prove concurrency.
        let (race_a, race_b) = tokio::join!(
            admin.client.rpc(
                "create_course_run_job",
                json!({
                    "p_course_run_id": race_run,
                    "p_payload": fee_payload(&race_preview["source_revision"], true),
                    "p_client_id": qa::util::random_uuid(),
                }),
            ),
            manager.client.rpc(
                "create_course_run_job",
                json!({
                    "p_course_run_id": race_run,
                    "p_payload": fee_payload(&race_preview["source_revision"], false),
                    "p_client_id": qa::util::random_uuid(),
                }),
            ),
        );
        let race_a = race_a?;
        let race_b = race_b?;
        assert_eq!([&race_a, &race_b].into_iter().filter(|r| r.is_ok()).count(), 2);
        let race_jobs = checked(
            fixture
                .service
                .from("jobs")
                .select("id")
                .eq("course_run_id", &race_run)
                .execute()
                .await?,
            "Check both concurrent race_run jobs persisted",
        )?;
        assert_eq!(race_jobs.as_array().map_or(0, Vec::len), 2);

        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": run,
                        "p_user_id": learner.id,
                        "p_status": "enrolled",
                    }),
                )
                .await?,
            "Enroll learner in course run",
        )?;
        let workspace = checked(
            learner
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?,
            "Read enrolled learner course_workspace",
        )?;
        assert_eq!(workspace["id"].as_str(), Some(run.as_str()));
        assert_eq!(workspace["access"]["learner"], true);
        assert_eq!(
            learner
                .client
                .from("building_blocks")
                .select("id")
                .execute()
                .await?
                .error_code(),
            Some("42501")
        );

        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": run,
                        "p_user_id": learner.id,
                        "p_status": "removed",
                    }),
                )
                .await?,
            "Remove learner enrolment",
        )?;
        assert_eq!(
            learner
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?
                .error_code(),
            Some("42501"),
            "Enrolment removal revokes the same participant's scoped workspace"
        );
        assert_eq!(
            learner
                .client
                .from("building_blocks")
                .select("id")
                .execute()
                .await?
                .error_code(),
            Some("42501")
        );

        let claim = checked(
            teacher
                .client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": job,
                        "p_idempotency_key": qa::util::random_uuid(),
                        "p_terms_version": quote["terms_version"],
                    }),
                )
                .await?,
            "Claim job as teacher",
        )?;
        assert_eq!(claim["status"], "confirmed");
        let claim_id = required_str(&claim["claim_id"], "claim.claim_id")?;
        let assignment_sessions = checked(
            teacher
                .client
                .from("assignment_sessions")
                .select("id")
                .eq("claim_id", claim_id)
                .execute()
                .await?,
            "Read assignment_sessions for claim",
        )?;
        assert_eq!(assignment_sessions.as_array().map_or(0, Vec::len), 2);

        let requests_after_claim = checked(
            client.client.rpc_empty("client_requests").await?,
            "Read client_requests after claim",
        )?;
        let claimed_req = requests_after_claim
            .as_array()
            .and_then(|arr| arr.iter().find(|row| row["job_id"].as_str() == Some(&job)))
            .ok_or_else(|| QaError::new("Claimed job missing from client_requests"))?;
        assert_eq!(
            claimed_req["assigned_lecturer_id"].as_str(),
            Some(teacher.id.as_str())
        );

        assert!(
            admin
                .client
                .rpc(
                    "set_job_commission",
                    json!({
                        "p_job_id": job,
                        "p_gross_amount": 200,
                        "p_gross_total_amount": 400,
                    }),
                )
                .await?
                .error
                .is_some()
        );

        let alias = block_sources
            .iter()
            .find(|row| row["is_primary"].as_bool() == Some(false))
            .ok_or_else(|| QaError::new("Non-primary alias source missing"))?;
        let alias_id = required_str(&alias["id"], "alias.id")?;
        let source_write = fixture
            .service
            .from("course_templates")
            .update(json!({ "building_block_source_id": alias_id }))
            .eq("id", &template)
            .execute()
            .await?;
        assert_eq!(source_write.error_code(), Some("23514"));

        checked(
            admin
                .client
                .rpc(
                    "set_user_active",
                    json!({ "p_user_id": teacher.id, "p_active": false }),
                )
                .await?,
            "Suspend teacher",
        )?;
        assert!(
            teacher
                .client
                .rpc("job_building_block_reference", json!({ "p_job_id": job }))
                .await?
                .error
                .is_some()
        );
        assert_eq!(
            teacher
                .client
                .from("building_blocks")
                .select("id")
                .execute()
                .await?
                .error_code(),
            Some("42501"),
            "Suspended staff are denied at the authenticated request boundary"
        );

        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": client.id,
                        "p_organisation_id": org,
                        "p_remove": true,
                    }),
                )
                .await?,
            "Remove client from organisation",
        )?;
        assert_eq!(
            checked(
                client.client.rpc_empty("client_requests").await?,
                "Client requests empty after org removal",
            )?,
            json!([])
        );

        println!(
            "PASS: actual Auth/password-only authentication/REST course building-block catalogue, exact PDF provenance, stale-source denial, run/session identity, gross/net isolation, idempotency/atomic competing offers, real whole-block claim, source freeze, scoped learner/client revocation and suspension."
        );
        Ok(())
    })
    .await
    .expect("api_course_building_blocks failed");
}
