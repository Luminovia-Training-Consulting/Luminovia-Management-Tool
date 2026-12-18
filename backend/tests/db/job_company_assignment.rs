//! Ported from `scripts/job-company-assignment-db-tests.mjs`.
//! Native company ownership through staff offers, lecturer eligibility and customer submissions.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{QaError, random_uuid};

fn jsonb(payload: &Value) -> Result<String, QaError> {
    Ok(format!("{}::jsonb", q(&serde_json::to_string(payload)?)))
}

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err("expected query/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn create_job(
    db: &TestDatabase,
    payload_jsonb: &str,
    company: &str,
    key: &str,
    actor_id: &str,
) -> Result<String, QaError> {
    let stmt = format!("select public.create_capacity_job({payload_jsonb},1,'{key}','{company}')");
    db.actor(actor_id, &stmt).await
}

async fn job_version(db: &TestDatabase, job: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select lifecycle_version from public.jobs where id='{job}'"
    ))
    .await
}

async fn manage_job(
    db: &TestDatabase,
    job: &str,
    company: &str,
    revision: &str,
    key: &str,
    request_actor: &str,
    action: &str,
) -> Result<String, QaError> {
    let body = jsonb(&json!({ "organisation_id": company }))?;
    let stmt =
        format!("select public.manage_job_offer('{job}','{action}',{revision},'{key}',{body})");
    db.actor(request_actor, &stmt).await
}

async fn job_owner(db: &TestDatabase, job: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select r.organisation_id::text||'|'||j.customer_name from public.jobs j join public.course_runs r on r.id=j.course_run_id where j.id='{job}'"
    ))
    .await
}

async fn job_lifecycle(db: &TestDatabase, job: &str, user: &str) -> Result<Value, QaError> {
    db.actor_json(user, &format!("select public.job_lifecycle('{job}')"))
        .await
}

async fn company_jobs(db: &TestDatabase, user: &str) -> Result<String, QaError> {
    db.actor(
        user,
        "select id from public.company_jobs_for_deletion() order by id",
    )
    .await
}

#[tokio::test]
async fn db_job_company_assignment() {
    if !qa::require_portal_test_mode("db_job_company_assignment") {
        return;
    }

    with_default_test_database("job_company", |db| async move {
        let manager = random_uuid();
        let admin = random_uuid();
        let company_a = random_uuid();
        let company_b = random_uuid();
        let lecturer = random_uuid();
        let blocked = random_uuid();
        let company_one = random_uuid();
        let company_two = random_uuid();
        let archived = random_uuid();

        let users = [
            (&manager, "management"),
            (&admin, "admin"),
            (&company_a, "client"),
            (&company_b, "client"),
            (&lecturer, "lecturer"),
            (&blocked, "lecturer"),
        ];
        let auth_values = users
            .iter()
            .map(|(id, _)| format!("('{id}', '{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = users
            .iter()
            .map(|(id, role)| format!("('{id}', '{role}')"))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "
    insert into auth.users(id, email) values
      {auth_values};
    insert into public.user_roles(user_id, role) values
      {role_values};
    insert into public.organisations(id, name, archived_at) values
      ('{company_one}', 'Fictional operator one', null),
      ('{company_two}', 'Fictional operator two', null),
      ('{archived}', 'Fictional retired operator', now());
    insert into public.client_organisation_memberships(user_id, organisation_id) values
      ('{company_a}', '{company_one}'), ('{company_b}', '{company_two}');
    insert into private.company_lecturer_blocks(organisation_id, lecturer_id, blocked, version) values
      ('{company_two}', '{blocked}', true, 1);
  "
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&lecturer, &blocked], true).await?;

        let payload = json!({
            "customer_name": "Browser-supplied name",
            "title": "Fictional scheduled offer",
            "delivery_type": "online",
            "time_zone": "Europe/Berlin",
            "status": "published",
            "currency": "EUR",
            "rate_unit": "fixed_total",
            "terms": "Fictional teaching terms",
            "amount": 95,
            "total_amount": 95,
            "sessions": [
                { "starts_at": "2042-02-04T11:00:00Z", "ends_at": "2042-02-04T13:00:00Z" },
                { "starts_at": "2042-02-05T08:30:00Z", "ends_at": "2042-02-05T12:00:00Z" },
            ],
        });
        let payload_jsonb = jsonb(&payload)?;

        let create = |company: &str, key: &str, actor_id: &str| {
            let db = db.clone();
            let payload_jsonb = payload_jsonb.clone();
            let company = company.to_owned();
            let key = key.to_owned();
            let actor_id = actor_id.to_owned();
            async move { create_job(&db, &payload_jsonb, &company, &key, &actor_id).await }
        };
        let version = |job: &str| {
            let db = db.clone();
            let job = job.to_owned();
            async move { job_version(&db, &job).await }
        };
        let manage =
            |job: &str, company: &str, revision: &str, key: &str, request_actor: &str, action: &str| {
                let db = db.clone();
                let job = job.to_owned();
                let company = company.to_owned();
                let revision = revision.to_owned();
                let key = key.to_owned();
                let request_actor = request_actor.to_owned();
                let action = action.to_owned();
                async move {
                    manage_job(&db, &job, &company, &revision, &key, &request_actor, &action).await
                }
            };
        let owner = |job: &str| {
            let db = db.clone();
            let job = job.to_owned();
            async move { job_owner(&db, &job).await }
        };
        let lifecycle = |job: &str, user: &str| {
            let db = db.clone();
            let job = job.to_owned();
            let user = user.to_owned();
            async move { job_lifecycle(&db, &job, &user).await }
        };
        let jobs = |user: &str| {
            let db = db.clone();
            let user = user.to_owned();
            async move { company_jobs(&db, &user).await }
        };

        let create_key = random_uuid();
        let job = create(&company_one, &create_key, &manager).await?;
        assert_eq!(create(&company_one, &create_key, &manager).await?, job);
        let conflict_err = create(&company_two, &create_key, &manager)
            .await
            .expect_err("expected idempotency conflict");
        assert!(
            conflict_err
                .message
                .to_ascii_lowercase()
                .contains("idempotency conflict"),
            "expected idempotency conflict, got: {conflict_err}"
        );
        let arch_err = create(&archived, &random_uuid(), &manager)
            .await
            .expect_err("expected Organisation unavailable");
        assert!(
            arch_err.matches("22023") && arch_err.message.contains("Organisation unavailable"),
            "expected 22023 Organisation unavailable, got: {arch_err}"
        );
        assert_rejects_with(create(&company_one, &random_uuid(), &company_a).await, "42501");
        assert_eq!(
            owner(&job).await?,
            format!("{company_one}|Fictional operator one")
        );
        assert_eq!(
            db.sql("select count(*) from public.organisations").await?,
            "3"
        );
        assert_eq!(
            db.sql("select count(*) from private.job_commission_offers")
                .await?,
            "0"
        );
        let lc_mgr = lifecycle(&job, &manager).await?;
        assert_eq!(lc_mgr["can_reassign_company"], true);
        assert_eq!(lc_mgr["organisation_id"], company_one);
        let public_state = lifecycle(&job, &lecturer).await?;
        assert_eq!(public_state["organisation_id"], Value::Null);
        assert_eq!(public_state["can_reassign_company"], false);
        assert_eq!(jobs(&company_a).await?, job);
        assert_eq!(jobs(&company_b).await?, "");
        println!(
            "PASS management binds an existing active company without requiring or creating a gross offer"
        );

        let before = version(&job).await?;
        let old_terms = db
            .sql(&format!(
                "select terms_version from public.jobs where id='{job}'"
            ))
            .await?;
        let move_key = random_uuid();
        assert_rejects_with(
            manage(
                &job,
                &company_two,
                &before,
                &random_uuid(),
                &company_a,
                "edit",
            )
            .await,
            "42501",
        );
        assert_rejects_with(
            manage(
                &job,
                &company_two,
                &before,
                &random_uuid(),
                &manager,
                "published",
            )
            .await,
            "22023",
        );
        let arch_move_err = manage(&job, &archived, &before, &random_uuid(), &manager, "edit")
            .await
            .expect_err("expected Organisation unavailable");
        assert!(
            arch_move_err.matches("22023")
                && arch_move_err.message.contains("Organisation unavailable"),
            "expected 22023 Organisation unavailable, got: {arch_move_err}"
        );
        assert_eq!(
            owner(&job).await?,
            format!("{company_one}|Fictional operator one")
        );
        assert_eq!(
            manage(&job, &company_two, &before, &move_key, &manager, "edit").await?,
            job
        );
        assert_eq!(
            manage(&job, &company_two, &before, &move_key, &manager, "edit").await?,
            job
        );
        assert_rejects_with(
            manage(&job, &company_one, &before, &random_uuid(), &manager, "edit").await,
            "40001",
        );
        assert_eq!(
            owner(&job).await?,
            format!("{company_two}|Fictional operator two")
        );
        assert_eq!(jobs(&company_a).await?, "");
        assert_eq!(jobs(&company_b).await?, job);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where resource_id='{job}' and action='job.company_assigned'"
            ))
            .await?,
            "1"
        );
        let expected_new_terms =
            (old_terms.parse::<i64>().map_err(|e| QaError::new(e.to_string()))? + 1).to_string();
        assert_eq!(
            db.sql(&format!(
                "select terms_version from public.jobs where id='{job}'"
            ))
            .await?,
            expected_new_terms
        );
        assert_eq!(
            db.actor(
                &blocked,
                &format!("select count(*) from public.jobs where id='{job}'")
            )
            .await?,
            "0"
        );
        let stale_claim = db
            .actor_json(
                &lecturer,
                &format!(
                    "select public.claim_job('{job}','{}',{old_terms})",
                    random_uuid()
                ),
            )
            .await?;
        assert_eq!(stale_claim["status"], "terms_changed");
        println!(
            "PASS reassignment moves company scope and block enforcement and invalidates stale lecturer consent"
        );

        let current_terms = db
            .sql(&format!(
                "select terms_version from public.jobs where id='{job}'"
            ))
            .await?;
        let claim = db
            .actor_json(
                &lecturer,
                &format!(
                    "select public.claim_job('{job}','{}',{current_terms})",
                    random_uuid()
                ),
            )
            .await?;
        assert_eq!(claim["status"], "confirmed");
        assert_eq!(lifecycle(&job, &manager).await?["can_reassign_company"], false);
        assert_rejects_with(
            manage(
                &job,
                &company_one,
                &version(&job).await?,
                &random_uuid(),
                &manager,
                "edit",
            )
            .await,
            "22023",
        );
        assert_eq!(
            owner(&job).await?,
            format!("{company_two}|Fictional operator two")
        );
        println!("PASS confirmed offers cannot be reassigned");

        let dispatch_job = create(&company_one, &random_uuid(), &manager).await?;
        let class_directory = db
            .actor_json(
                &company_a,
                &format!(
                    "select public.save_company_dispatch_class('{company_one}',null,'Fictional class','https://meet.example.invalid/class')"
                ),
            )
            .await?;
        let class_id = class_directory["classes"][0]["id"]
            .as_str()
            .expect("class id")
            .to_owned();
        let renamed = db
            .actor_json(
                &company_a,
                &format!(
                    "select public.save_company_dispatch_class('{company_one}','{class_id}','Fictional renamed class','https://meet.example.invalid/class')"
                ),
            )
            .await?;
        assert_eq!(renamed["classes"][0]["name"], "Fictional renamed class");
        let contact_json = jsonb(&json!({
            "name": "Fictional coordinator",
            "email": "desk@example.invalid",
            "phone": "",
        }))?;
        db.actor(
            &company_a,
            &format!(
                "select public.save_company_dispatch_settings('{company_one}',null,{contact_json})"
            ),
        )
        .await?;
        assert_rejects_with(
            db.actor(
                &company_b,
                &format!("select public.company_class_directory('{company_one}')"),
            )
            .await,
            "42501",
        );
        assert_rejects_with(
            db.actor(
                &company_a,
                &format!(
                    "select public.save_company_dispatch_class('{company_one}',null,'Bad link','javascript:alert(1)')"
                ),
            )
            .await,
            "22023",
        );
        let company_offer = db
            .actor_json(
                &company_a,
                &format!("select public.job_detail('{dispatch_job}')"),
            )
            .await?;
        assert_eq!(company_offer["amount"], Value::Null);
        assert_eq!(company_offer["terms"], "");
        assert_eq!(
            lifecycle(&dispatch_job, &company_a).await?["max_net_budget"],
            Value::Null
        );
        let dispatch_version = version(&dispatch_job).await?;
        assert_rejects_with(
            db.actor(
                &company_b,
                &format!(
                    "select public.save_job_dispatch('{dispatch_job}','{class_id}',{dispatch_version})"
                ),
            )
            .await,
            "42501",
        );
        assert_eq!(
            db.actor(
                &company_a,
                &format!(
                    "select public.save_job_dispatch('{dispatch_job}','{class_id}',{dispatch_version})"
                ),
            )
            .await?,
            dispatch_job
        );
        let lc_dispatch_a = lifecycle(&dispatch_job, &company_a).await?;
        assert_eq!(lc_dispatch_a["class_id"], class_id);
        assert_eq!(
            lc_dispatch_a["meeting_url"],
            "https://meet.example.invalid/class"
        );
        assert_eq!(
            lifecycle(&dispatch_job, &manager).await?["dispatch_contact"]["name"],
            "Fictional coordinator"
        );
        let lc_dispatch_lec = lifecycle(&dispatch_job, &lecturer).await?;
        assert_eq!(lc_dispatch_lec["meeting_url"], Value::Null);
        assert_eq!(lc_dispatch_lec["dispatch_contact"], Value::Null);
        assert_rejects_with(
            db.actor(
                &company_a,
                &format!("select public.save_job_dispatch('{dispatch_job}',null,{dispatch_version})"),
            )
            .await,
            "PT409",
        );
        let move_version = version(&dispatch_job).await?;
        let bad_move_json = jsonb(&json!({
            "organisation_id": company_two,
            "class_id": class_id,
        }))?;
        assert_rejects_with(
            db.actor(
                &manager,
                &format!(
                    "select public.manage_job_offer('{dispatch_job}','edit',{move_version},'{}',{bad_move_json})",
                    random_uuid()
                ),
            )
            .await,
            "42501",
        );
        assert_eq!(
            owner(&dispatch_job).await?,
            format!("{company_one}|Fictional operator one")
        );
        manage(
            &dispatch_job,
            &company_two,
            &move_version,
            &random_uuid(),
            &manager,
            "edit",
        )
        .await?;
        let lc_dispatch_b = lifecycle(&dispatch_job, &company_b).await?;
        assert_eq!(lc_dispatch_b["class_id"], Value::Null);
        assert_eq!(lc_dispatch_b["dispatch_contact"], Value::Null);
        println!(
            "PASS classes without Premium, own company editing, meeting/contact snapshots and atomic company moves"
        );

        let legacy = create(&company_one, &random_uuid(), &admin).await?;
        let run = db
            .sql(&format!(
                "select course_run_id from public.jobs where id='{legacy}'"
            ))
            .await?;
        // Model a job seeded directly before the staff creator wrote its audit marker.
        db.sql(&format!(
            "delete from public.audit_events where resource_id='{legacy}'
    and action in ('job.created.draft','job.created.published')"
        ))
        .await?;
        assert_eq!(
            lifecycle(&legacy, &manager).await?["can_reassign_company"],
            true
        );
        let detail = |user: &str| {
            let db = db.clone();
            let user = user.to_owned();
            let stmt = format!("select public.job_detail('{legacy}')");
            async move { db.actor(&user, &stmt).await }
        };
        let workspace = |user: &str| {
            let db = db.clone();
            let user = user.to_owned();
            let stmt = format!("select public.course_workspace('{run}')");
            async move { db.actor(&user, &stmt).await }
        };
        let own_runs = |user: &str| {
            let db = db.clone();
            let user = user.to_owned();
            let stmt = format!("select count(*) from public.course_runs where id='{run}'");
            async move { db.actor(&user, &stmt).await }
        };
        let detail_a: Value = serde_json::from_str(&detail(&company_a).await?)?;
        assert_eq!(detail_a["dispatch_only"], true);
        let ws_a: Value = serde_json::from_str(&workspace(&company_a).await?)?;
        assert_eq!(ws_a["id"], run);
        assert_rejects_with(detail(&company_b).await, "42501");
        assert_rejects_with(lifecycle(&legacy, &company_b).await, "42501");
        assert_rejects_with(workspace(&company_b).await, "42501");
        assert_eq!(own_runs(&company_b).await?, "0");
        assert_eq!(
            db.actor(
                &company_b,
                &format!("select count(*) from public.jobs where id='{legacy}'")
            )
            .await?,
            "0"
        );
        assert_rejects_with(
            db.actor(&company_a, "select public.job_discovery()").await,
            "42501",
        );
        manage(
            &legacy,
            &company_two,
            &version(&legacy).await?,
            &random_uuid(),
            &manager,
            "edit",
        )
        .await?;
        assert_rejects_with(detail(&company_a).await, "42501");
        assert_rejects_with(workspace(&company_a).await, "42501");
        assert_eq!(own_runs(&company_a).await?, "0");
        let detail_b: Value = serde_json::from_str(&detail(&company_b).await?)?;
        assert_eq!(detail_b["dispatch_only"], true);
        let ws_b: Value = serde_json::from_str(&workspace(&company_b).await?)?;
        assert_eq!(ws_b["id"], run);
        assert_eq!(own_runs(&company_b).await?, "1");
        assert!(!jobs(&company_a).await?.contains(&legacy));
        assert!(jobs(&company_b).await?.contains(&legacy));
        println!(
            "PASS legacy offers can move and former companies lose listing, detail and workspace access"
        );

        let shared = create(&company_one, &random_uuid(), &admin).await?;
        db.sql(&format!(
            "insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
    select course_run_id,'{lecturer}','enrolled','{admin}' from public.jobs where id='{shared}'"
        ))
        .await?;
        assert_eq!(
            lifecycle(&shared, &manager).await?["can_reassign_company"],
            false
        );
        assert_rejects_with(
            manage(
                &shared,
                &company_two,
                &version(&shared).await?,
                &random_uuid(),
                &manager,
                "edit",
            )
            .await,
            "22023",
        );
        println!("PASS protected course participants keep their original company");

        let company_request = json!({
            "title": payload["title"],
            "description": "Teach a fictional technical workshop.",
            "delivery_type": payload["delivery_type"],
            "time_zone": payload["time_zone"],
            "currency": payload["currency"],
            "rate_unit": payload["rate_unit"],
            "sessions": payload["sessions"],
            "gross_amount": payload["amount"],
            "gross_total_amount": payload["total_amount"],
        });
        let req_jsonb = jsonb(&company_request)?;
        let brief = jsonb(&json!({ "teaching_units": 5, "unit_minutes": 60 }))?;
        assert_rejects_with(
            db.actor(
                &company_a,
                &format!(
                    "select public.create_client_request_with_brief('{company_two}',{req_jsonb},'{}',{brief})",
                    random_uuid()
                ),
            )
            .await,
            "42501",
        );
        let request = db
            .actor(
                &company_a,
                &format!(
                    "select public.create_client_request_with_brief('{company_one}',{req_jsonb},'{}',{brief})",
                    random_uuid()
                ),
            )
            .await?;
        db.actor(&admin, "select public.configure_compensation_policy(35,55,0)")
            .await?;
        let terms_str = payload["terms"].as_str().expect("terms str");
        let customer_job = db
            .actor(
                &admin,
                &format!(
                    "select public.publish_client_request('{request}',null,'{terms_str}',false,null)"
                ),
            )
            .await?;
        assert_eq!(
            owner(&customer_job).await?,
            format!("{company_one}|Fictional operator one")
        );
        assert_eq!(
            lifecycle(&customer_job, &manager).await?["can_reassign_company"],
            false
        );
        assert_rejects_with(
            manage(
                &customer_job,
                &company_two,
                &version(&customer_job).await?,
                &random_uuid(),
                &admin,
                "edit",
            )
            .await,
            "22023",
        );
        println!(
            "PASS a company request remains bound to its authorised submitting organisation after publication"
        );
        Ok(())
    })
    .await
    .expect("db_job_company_assignment failed");
}
