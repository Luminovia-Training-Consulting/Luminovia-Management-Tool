//! Ported from `scripts/course-assignment-management-db-tests.mjs`.
//! Exercise existing and new course/job paths under actual SQL actor permissions.

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

enum RpcArg {
    Null,
    Bool(bool),
    Int(i64),
    Text(String),
    Jsonb(Value),
}

impl RpcArg {
    fn text(s: impl Into<String>) -> Self {
        Self::Text(s.into())
    }

    fn to_sql(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Int(n) => n.to_string(),
            Self::Text(s) => q(s),
            Self::Jsonb(v) => format!("{}::jsonb", q(&v.to_string())),
        }
    }
}

#[tokio::test]
async fn db_course_assignment_management() {
    if !crate::qa::require_portal_test_mode("db_course_assignment_management") {
        return;
    }

    with_default_test_database("course_assignment_management", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let former = random_uuid();
        let replacement = random_uuid();
        let peer = random_uuid();
        let company_lecturer = random_uuid();
        let foreign_company_lecturer = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let selected = random_uuid();
        let newest = random_uuid();
        let archived = random_uuid();
        let foreign = random_uuid();

        let roles = [
            (&admin, "admin"),
            (&manager, "management"),
            (&former, "lecturer"),
            (&replacement, "lecturer"),
            (&peer, "lecturer"),
            (&company_lecturer, "lecturer"),
            (&foreign_company_lecturer, "lecturer"),
        ];
        let users_values = roles
            .iter()
            .map(|(id, _)| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id,email) values {users_values};\n    insert into public.user_roles(user_id,role) values {roles_values};\n    insert into public.organisations(id,name) values ({company_q}, 'Fictional College'), ({other_company_q}, 'Fictional Studio');\n    insert into public.user_roles(user_id,role) values\n      ({cl_q},'client'),({fcl_q},'client');\n    insert into public.client_organisation_memberships(organisation_id,user_id) values\n      ({company_q},{cl_q}),({other_company_q},{fcl_q});\n    insert into public.organisation_contacts(id,organisation_id,name,created_at,archived_at) values\n      ({selected_q},{company_q},'Selected coordinator','2025-01-01',null),\n      ({newest_q},{company_q},'Newest coordinator','2025-02-01',null),\n      ({archived_q},{company_q},'Archived coordinator','2025-03-01',now()),\n      ({foreign_q},{other_company_q},'Another company coordinator','2025-04-01',null);\n  ",
            company_q = q(&company),
            other_company_q = q(&other_company),
            cl_q = q(&company_lecturer),
            fcl_q = q(&foreign_company_lecturer),
            selected_q = q(&selected),
            newest_q = q(&newest),
            archived_q = q(&archived),
            foreign_q = q(&foreign),
        ))
        .await?;

        let rpc = |who: &str, name: &str, args: Vec<RpcArg>| {
            let db = db.clone();
            let who = who.to_owned();
            let args_sql = args.iter().map(RpcArg::to_sql).collect::<Vec<_>>().join(",");
            let stmt = format!("select to_jsonb(public.{name}({args_sql}))");
            async move { db.actor_json(&who, &stmt).await }
        };

        let sessions = json!([
            { "starts_at": "2042-03-04T09:00:00Z", "ends_at": "2042-03-04T11:00:00Z" },
            { "starts_at": "2042-03-05T09:00:00Z", "ends_at": "2042-03-05T11:00:00Z" },
        ]);
        let job_val = rpc(
            &manager,
            "create_capacity_job",
            vec![
                RpcArg::Jsonb(json!({
                    "title": "Fictional assignment",
                    "customer_name": "Fictional College",
                    "delivery_type": "online",
                    "location": "https://private-facility.example.invalid/meeting",
                    "status": "published",
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "amount": 150,
                    "total_amount": 150,
                    "terms": "Accepted original terms",
                    "requires_contract": false,
                    "claim_deadline": "2042-03-03T09:00:00Z",
                    "sessions": sessions,
                })),
                RpcArg::Int(1),
                RpcArg::text(random_uuid()),
                RpcArg::text(&company),
            ],
        )
        .await?;
        let job = job_val
            .as_str()
            .ok_or_else(|| QaError::new("create_capacity_job did not return uuid string"))?
            .to_owned();
        let run = db
            .sql(&format!(
                "select course_run_id from public.jobs where id = {}",
                q(&job)
            ))
            .await?;

        let briefing = |who: &str| rpc(who, "job_briefing", vec![RpcArg::text(&job)]);
        let lifecycle = |who: &str| rpc(who, "job_lifecycle", vec![RpcArg::text(&job)]);

        assert!(briefing(&manager).await?["fallback_contact"].is_null());
        db.sql(&format!(
            "update public.organisation_contacts set email = 'dispatch@example.invalid' where id = {}",
            q(&newest)
        ))
        .await?;
        assert_eq!(
            briefing(&manager).await?["fallback_contact"]["name"],
            "Newest coordinator"
        );
        assert!(briefing(&peer).await?["fallback_contact"].is_null());
        assert!(lifecycle(&peer).await?["dispatch_contact"].is_null());

        rpc(
            &admin,
            "set_company_premium",
            vec![
                RpcArg::text(&company),
                RpcArg::Bool(true),
                RpcArg::Int(0),
                RpcArg::text(random_uuid()),
            ],
        )
        .await?;
        let workspace = rpc(&manager, "course_workspace", vec![RpcArg::text(&run)]).await?;
        let settings_version = workspace["settings_version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing workspace.settings_version"))?;
        let err = rpc(
            &manager,
            "course_workspace_action",
            vec![
                RpcArg::text(&run),
                RpcArg::text("contact_select"),
                RpcArg::Jsonb(json!({ "contact_id": foreign })),
                RpcArg::Int(settings_version),
            ],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        rpc(
            &manager,
            "course_workspace_action",
            vec![
                RpcArg::text(&run),
                RpcArg::text("contact_select"),
                RpcArg::Jsonb(json!({ "contact_id": selected })),
                RpcArg::Int(settings_version),
            ],
        )
        .await?;
        let saved = rpc(&manager, "course_workspace", vec![RpcArg::text(&run)]).await?;
        assert_eq!(saved["selected_contact_id"], selected);
        assert_eq!(saved["contact"]["name"], "Selected coordinator");
        assert_eq!(
            briefing(&manager).await?["fallback_contact"]["name"],
            "Selected coordinator"
        );

        let explicit = rpc(
            &manager,
            "save_job_briefing",
            vec![
                RpcArg::text(&job),
                RpcArg::Int(0),
                RpcArg::text(random_uuid()),
                RpcArg::Jsonb(json!({
                    "contact_name": "Assignment coordinator",
                    "reference_label": "Fictional source",
                })),
            ],
        )
        .await?;
        assert_eq!(explicit["contact_name"], "Assignment coordinator");
        assert!(explicit["fallback_contact"].is_null());
        assert_eq!(briefing(&peer).await?["contact_name"], "");
        assert!(briefing(&peer).await?["fallback_contact"].is_null());
        let explicit_version = explicit["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing explicit.version"))?;
        rpc(
            &manager,
            "save_job_briefing",
            vec![
                RpcArg::text(&job),
                RpcArg::Int(explicit_version),
                RpcArg::text(random_uuid()),
                RpcArg::Jsonb(json!({
                    "reference_label": "Updated fictional source",
                })),
            ],
        )
        .await?;
        assert_eq!(
            briefing(&manager).await?["fallback_contact"]["name"],
            "Selected coordinator"
        );
        println!("PASS contact precedence, read-back, authored reference and pre-claim privacy");

        assert_eq!(
            rpc(&company_lecturer, "job_detail", vec![RpcArg::text(&job)]).await?["customer_name"],
            "Fictional College"
        );
        assert_eq!(
            rpc(
                &foreign_company_lecturer,
                "job_detail",
                vec![RpcArg::text(&job)]
            )
            .await?["customer_name"],
            ""
        );
        let company_filter = json!({ "customer": "Fictional College" });
        let own_company_offers = rpc(
            &company_lecturer,
            "job_discovery",
            vec![
                RpcArg::Jsonb(company_filter.clone()),
                RpcArg::Null,
                RpcArg::Int(20),
            ],
        )
        .await?;
        let own_ids: Vec<&str> = own_company_offers["items"]
            .as_array()
            .ok_or_else(|| QaError::new("expected items array"))?
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        assert_eq!(own_ids, vec![job.as_str()]);

        let foreign_company_offers = rpc(
            &foreign_company_lecturer,
            "job_discovery",
            vec![RpcArg::Jsonb(company_filter), RpcArg::Null, RpcArg::Int(20)],
        )
        .await?;
        assert_eq!(foreign_company_offers["items"], json!([]));

        let marketplace = rpc(&peer, "job_detail", vec![RpcArg::text(&job)]).await?;
        assert_eq!(marketplace["customer_name"], "");
        assert!(marketplace["customer_reveal_at"].is_null());
        assert!(
            marketplace["job_sessions"]
                .as_array()
                .is_some_and(|s| !s.is_empty())
        );

        let searched = rpc(
            &peer,
            "job_discovery",
            vec![
                RpcArg::Jsonb(json!({ "customer": "Fictional College" })),
                RpcArg::Null,
                RpcArg::Int(20),
            ],
        )
        .await?;
        assert_eq!(searched["items"], json!([]));

        takeover_lecturer_fixtures(&db, &[&former, &replacement], true).await?;
        let original = rpc(
            &former,
            "claim_job",
            vec![
                RpcArg::text(&job),
                RpcArg::text(random_uuid()),
                RpcArg::Int(1),
            ],
        )
        .await?;
        assert_eq!(original["status"], "confirmed");
        let original_claim_id = original["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing original.claim_id"))?
            .to_owned();

        // Test current actor reads on both sides of the disclosure rule before
        // opting into immediate disclosure for the existing far-future fixture.
        let policy = rpc(&manager, "assignment_customer_settings", vec![]).await?;
        assert_eq!(
            policy,
            json!({
                "mode": "scheduled",
                "lead_hours": 168,
                "revision": 0,
            })
        );
        let err = rpc(&former, "assignment_customer_settings", vec![])
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = rpc(
            &former,
            "save_assignment_customer_settings",
            vec![
                RpcArg::text("on_confirmation"),
                RpcArg::Int(168),
                RpcArg::Int(0),
            ],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let redacted = rpc(&former, "job_detail", vec![RpcArg::text(&job)]).await?;
        assert_eq!(redacted["customer_name"], "");
        assert_eq!(redacted["customer_hidden"], true);
        let reveal_at: jiff::Timestamp = redacted["customer_reveal_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing customer_reveal_at"))?
            .parse()
            .map_err(|e| QaError::new(format!("parse customer_reveal_at: {e}")))?;
        let first_session_start: jiff::Timestamp = sessions[0]["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing sessions[0].starts_at"))?
            .parse()
            .map_err(|e| QaError::new(format!("parse session starts_at: {e}")))?;
        assert_eq!(
            reveal_at,
            first_session_start - jiff::SignedDuration::from_hours(168)
        );
        assert!(briefing(&former).await?["fallback_contact"].is_null());
        assert!(lifecycle(&former).await?["dispatch_contact"].is_null());
        assert!(
            rpc(&former, "course_workspace", vec![RpcArg::text(&run)]).await?["contact"].is_null()
        );
        assert_eq!(
            rpc(&manager, "job_detail", vec![RpcArg::text(&job)]).await?["customer_name"],
            "Fictional College"
        );
        assert_eq!(
            db.actor(
                &former,
                &format!(
                    "select\n        (select count(*) from public.jobs where id={}),\n        (select count(*) from public.course_runs where id={}),\n        (select count(*) from public.organisations where id={})",
                    q(&job),
                    q(&run),
                    q(&company)
                )
            )
            .await?,
            "0|0|0"
        );
        assert_eq!(
            rpc(
                &former,
                "assignment_confirmation",
                vec![RpcArg::text(&original_claim_id)]
            )
            .await?["data"]["customer_name"],
            ""
        );

        let calendar = db
            .actor_json(
                &former,
                &format!(
                    "select public.assignment_calendar_metadata(array[{}::uuid])",
                    q(&job)
                ),
            )
            .await?;
        assert_eq!(calendar[0]["organisation_name"], "");
        assert!(calendar[0]["organisation_id"].is_null());
        let offer_row = rpc(&former, "job_offers", vec![])
            .await?
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["id"] == job))
            .cloned()
            .ok_or_else(|| QaError::new("expected job in job_offers"))?;
        assert_eq!(offer_row["customer_name"], "");

        // One statement timestamps both sides of the boundary. Roll back the
        // artificial allocation dates so legacy metadata/replacement checks still
        // use their own booked intervals.
        let claims_json = json!({ "sub": former, "role": "authenticated" }).to_string();
        db.sql(&format!(
            "\n      begin;\n      do $boundary$\n      declare\n        cutover timestamptz := statement_timestamp() + interval '168 hours';\n        slot uuid := (select id from public.assignment_sessions where claim_id={claim_q} order by starts_at limit 1);\n      begin\n        update public.assignment_sessions set starts_at=cutover+interval '1 microsecond', ends_at=cutover+interval '1 hour' where id=slot;\n        perform set_config('request.jwt.claims', {claims_q}, true);\n        set local role authenticated;\n        assert (public.job_detail({job_q})->>'customer_hidden')::boolean;\n        reset role;\n        update public.assignment_sessions set starts_at=cutover where id=slot;\n        set local role authenticated;\n        assert public.job_detail({job_q})->>'customer_name' = 'Fictional College';\n        reset role;\n      end\n      $boundary$;\n      rollback;\n    ",
            claim_q = q(&original_claim_id),
            claims_q = q(&claims_json),
            job_q = q(&job),
        ))
        .await?;

        let current_change = rpc(&former, "changeable_assignments", vec![])
            .await?
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["claim_id"] == original_claim_id))
            .map(|item| item["current"].clone())
            .ok_or_else(|| QaError::new("expected claim in changeable_assignments"))?;
        assert_eq!(current_change["location_hidden"], true);
        assert_eq!(current_change["location"], "");
        assert!(current_change["readiness"].is_null());
        let err = rpc(
            &former,
            "save_assignment_change",
            vec![
                RpcArg::Null,
                RpcArg::text(&original_claim_id),
                RpcArg::Jsonb(json!({
                    "reason": "Fictional location amendment",
                    "changes": {
                        "location": "https://another-facility.example.invalid/meeting",
                    },
                })),
                RpcArg::Int(0),
                RpcArg::text(random_uuid()),
            ],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let settings = rpc(
            &manager,
            "save_assignment_customer_settings",
            vec![
                RpcArg::text("on_confirmation"),
                RpcArg::Int(168),
                RpcArg::Int(0),
            ],
        )
        .await?;
        assert_eq!(
            settings,
            json!({
                "mode": "on_confirmation",
                "lead_hours": 168,
                "revision": 1,
            })
        );
        let err = rpc(
            &manager,
            "save_assignment_customer_settings",
            vec![
                RpcArg::text("management_only"),
                RpcArg::Int(168),
                RpcArg::Int(0),
            ],
        )
        .await
        .expect_err("expected 40001");
        assert!(err.matches("40001"), "{err}");
        assert_eq!(
            rpc(&former, "job_detail", vec![RpcArg::text(&job)]).await?["customer_name"],
            "Fictional College"
        );
        assert_eq!(
            db.actor(
                &former,
                &format!("select customer_name from public.jobs where id={}", q(&job))
            )
            .await?,
            "Fictional College"
        );
        assert_eq!(
            briefing(&former).await?["fallback_contact"]["name"],
            "Selected coordinator"
        );
        println!("PASS versioned disclosure policy, marketplace, confirmed job, raw RLS, workspace, PDF data and calendar");

        let original_terms = db
            .sql(&format!(
                "select jsonb_build_array(amount,total_amount,terms,terms_version)\n    from public.job_claims where id = {}",
                q(&original_claim_id)
            ))
            .await?;
        let mut current = lifecycle(&manager).await?;
        assert_eq!(current["can_edit"], false);
        assert_eq!(current["can_edit_metadata"], true);
        assert_eq!(
            current["replaceable_claim_ids"],
            json!([original_claim_id.as_str()])
        );
        assert_eq!(lifecycle(&former).await?["can_edit_metadata"], false);
        let metadata = json!({
            "title": "Updated fictional listing",
            "description": "Updated overview",
        });
        let current_version = current["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing current.version"))?;
        let err = rpc(
            &former,
            "manage_job_offer",
            vec![
                RpcArg::text(&job),
                RpcArg::text("edit_metadata"),
                RpcArg::Int(current_version),
                RpcArg::text(random_uuid()),
                RpcArg::Jsonb(metadata.clone()),
            ],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = rpc(
            &manager,
            "manage_job_offer",
            vec![
                RpcArg::text(&job),
                RpcArg::text("edit_metadata"),
                RpcArg::Int(current_version),
                RpcArg::text(random_uuid()),
                RpcArg::Jsonb(json!({
                    "title": "Updated fictional listing",
                    "description": "Updated overview",
                    "terms": "Unreviewed terms",
                })),
            ],
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let metadata_key = random_uuid();
        assert_eq!(
            rpc(
                &manager,
                "manage_job_offer",
                vec![
                    RpcArg::text(&job),
                    RpcArg::text("edit_metadata"),
                    RpcArg::Int(current_version),
                    RpcArg::text(&metadata_key),
                    RpcArg::Jsonb(metadata.clone()),
                ],
            )
            .await?,
            job
        );
        assert_eq!(
            rpc(
                &manager,
                "manage_job_offer",
                vec![
                    RpcArg::text(&job),
                    RpcArg::text("edit_metadata"),
                    RpcArg::Int(current_version),
                    RpcArg::text(&metadata_key),
                    RpcArg::Jsonb(metadata.clone()),
                ],
            )
            .await?,
            job
        );
        assert_eq!(
            db.sql(&format!("select title from public.jobs where id = {}", q(&job)))
                .await?,
            "Updated fictional listing"
        );
        println!("PASS versioned metadata editing on occupied work preserves contractual fields");

        let candidates = rpc(
            &manager,
            "job_replacement_candidates",
            vec![RpcArg::text(&original_claim_id), RpcArg::text("")],
        )
        .await?;
        let candidates_arr = candidates
            .as_array()
            .ok_or_else(|| QaError::new("expected candidates array"))?;
        assert!(!candidates_arr.iter().any(|c| c["id"] == former));
        let target = candidates_arr
            .iter()
            .find(|c| c["id"] == replacement)
            .cloned()
            .ok_or_else(|| QaError::new("expected replacement candidate"))?;
        assert_eq!(target["eligibility"], "eligible");
        assert!(target["quote"].is_null());
        let err = rpc(
            &former,
            "job_replacement_candidates",
            vec![RpcArg::text(&original_claim_id), RpcArg::text("")],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        // The marketplace deadline has elapsed while the course is still in the future.
        let sibling_draft = random_uuid();
        db.sql(&format!(
            "insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,\n      amount,total_amount,currency,rate_unit,terms)\n      values({},{},'Parallel draft','Fictional College','online','draft',\n        50,50,'EUR','fixed_total','Fictional parallel terms')",
            q(&sibling_draft),
            q(&run),
        ))
        .await?;
        let deadline = "2025-01-01 09:00:00+00";
        db.sql(&format!(
            "update public.jobs set claim_deadline = {} where id = {}",
            q(deadline),
            q(&job)
        ))
        .await?;
        current = lifecycle(&manager).await?;
        let target_terms_version = target["terms_version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing target.terms_version"))?;
        let lifecycle_version = current["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing lifecycle version"))?;
        let replace = |who: &str, request: &str, reason: &str| {
            rpc(
                who,
                "replace_job_lecturer",
                vec![
                    RpcArg::text(&original_claim_id),
                    RpcArg::text(&replacement),
                    RpcArg::Int(target_terms_version),
                    RpcArg::Int(lifecycle_version),
                    RpcArg::text(request),
                    RpcArg::text(reason),
                ],
            )
        };
        let err = replace(&former, &random_uuid(), "Fictional staffing change")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let event = random_uuid();
        db.sql(&format!(
            "insert into public.personal_events(id,user_id,title,starts_at,ends_at)\n    values({},{},'Fictional conflict',{},{})",
            q(&event),
            q(&replacement),
            q(sessions[1]["starts_at"].as_str().unwrap()),
            q(sessions[1]["ends_at"].as_str().unwrap()),
        ))
        .await?;
        assert_eq!(
            replace(&manager, &random_uuid(), "Fictional staffing change").await?["status"],
            "conflict"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id = {}",
                q(&original_claim_id)
            ))
            .await?,
            "confirmed"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications\n    where kind = 'claim_cancelled' and resource_id = {}",
                q(&original_claim_id)
            ))
            .await?,
            "0"
        );
        db.sql(&format!(
            "delete from public.personal_events where id = {}",
            q(&event)
        ))
        .await?;
        let request = random_uuid();
        let result = replace(&manager, &request, "Fictional staffing change").await?;
        assert_eq!(result["status"], "confirmed");
        assert_eq!(
            replace(&manager, &request, "Fictional staffing change").await?,
            result
        );
        let err = replace(&manager, &request, "Conflicting retry payload")
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id = {}",
                q(&job)
            ))
            .await?,
            "filled"
        );
        assert_eq!(
            db.sql(&format!(
                "select claim_deadline from public.jobs where id = {}",
                q(&job)
            ))
            .await?,
            deadline
        );
        assert_eq!(
            db.sql(&format!(
                "select jsonb_build_array(amount,total_amount,terms,terms_version)\n    from public.job_claims where id = {}",
                q(&original_claim_id)
            ))
            .await?,
            original_terms
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions\n    where claim_id = {} and released_at is not null",
                q(&original_claim_id)
            ))
            .await?,
            "2"
        );
        let result_claim_id = result["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing result.claim_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions\n    where claim_id = {} and lecturer_id = {} and released_at is null",
                q(result_claim_id),
                q(&replacement)
            ))
            .await?,
            "2"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where\n    (user_id, kind, resource_id) in (\n      ({}::uuid, 'claim_cancelled', {}::uuid),\n      ({}::uuid, 'claim_confirmed', {}::uuid)\n    )",
                q(&former),
                q(&original_claim_id),
                q(&replacement),
                q(result_claim_id),
            ))
            .await?,
            "2"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id = {}",
                q(&sibling_draft)
            ))
            .await?,
            "draft"
        );
        let former_inbox = rpc(&former, "notification_inbox", vec![]).await?;
        let removal = former_inbox["items"]
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["kind"] == "claim_cancelled"))
            .ok_or_else(|| QaError::new("expected claim_cancelled in former inbox"))?;
        assert_eq!(removal["assignment_removed"], true);
        assert_eq!(removal["removal_reason"], "Fictional staffing change");
        let replacement_inbox = rpc(&replacement, "notification_inbox", vec![]).await?;
        assert!(
            !replacement_inbox["items"]
                .as_array()
                .ok_or_else(|| QaError::new("expected replacement inbox items"))?
                .iter()
                .any(|item| {
                    item["assignment_replaced"].as_bool().unwrap_or(false)
                        || item["assignment_removed"].as_bool().unwrap_or(false)
                })
        );
        let err = briefing(&former).await.expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            briefing(&replacement).await?["fallback_contact"]["name"],
            "Selected coordinator"
        );

        println!(
            "PASS atomic replacement, conflict rollback, expired marketplace deadline, idempotency and committed notices"
        );
        Ok(())
    })
    .await
    .expect("db_course_assignment_management failed");
}
