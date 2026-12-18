//! Ported from `scripts/staffed-course-publication-db-tests.mjs`.
//! Publishes staffed drafts through the real assignment and offer RPCs.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    takeover::takeover_lecturer_fixtures,
    util::random_uuid,
};

struct Draft {
    run: String,
    job: String,
}

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn create_draft(
    db: &TestDatabase,
    template: &str,
    company: &str,
    label: &str,
    start: &str,
    origin_actor: Option<&str>,
) -> Result<Draft, QaError> {
    let run = random_uuid();
    let job = random_uuid();
    let claims_sql = match origin_actor {
        Some(actor_id) => {
            let claims = json!({
                "sub": actor_id,
                "role": "authenticated",
                "aal": "aal1",
            })
            .to_string();
            format!(
                "select set_config('request.jwt.claims', {}, true);",
                q(&claims)
            )
        }
        None => String::new(),
    };
    db.sql(&format!(
        "\n      begin;\n      {claims_sql}\n      insert into public.course_runs(id,template_id,organisation_id,published) values\n        ({},{},{},false);\n      insert into public.course_sessions(course_run_id,starts_at,ends_at) values\n        ({},{start_q}::timestamptz,{start_q}::timestamptz + interval '1 hour'),\n        ({},{start_q}::timestamptz + interval '1 day',{start_q}::timestamptz + interval '1 day 1 hour');\n      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)\n      values ({},{},{},'Fictional customer','online','draft',100,'EUR','fixed_total',100,'Fictional terms',true);\n      insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)\n      select {},id,starts_at,ends_at from public.course_sessions\n      where course_run_id={};\n      commit;\n    ",
        q(&run),
        q(template),
        q(company),
        q(&run),
        q(&run),
        q(&job),
        q(&run),
        q(label),
        q(&job),
        q(&run),
        start_q = q(start),
    ))
    .await?;
    Ok(Draft { run, job })
}

async fn rpc(db: &TestDatabase, who: &str, operation: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select to_jsonb(public.{operation})"))
        .await
}

async fn preview(db: &TestDatabase, who: &str, draft: &Draft) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        &format!("course_offer_publication_preview({})", q(&draft.job)),
    )
    .await
}

async fn job_version(db: &TestDatabase, draft: &Draft) -> Result<i64, QaError> {
    let raw = db
        .sql(&format!(
            "select lifecycle_version from public.jobs where id={}",
            q(&draft.job)
        ))
        .await?;
    raw.trim()
        .parse::<i64>()
        .map_err(|e| QaError::new(format!("invalid lifecycle_version '{raw}': {e}")))
}

async fn job_state(db: &TestDatabase, draft: &Draft) -> Result<String, QaError> {
    db.sql(&format!(
        "select status from public.jobs where id={}",
        q(&draft.job)
    ))
    .await
}

async fn assigned_calendar(db: &TestDatabase, claim_id: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "select jsonb_agg(to_jsonb(session) order by session.id)::text\n      from public.assignment_sessions session where session.claim_id={}",
        q(claim_id)
    ))
    .await
}

async fn claim_snapshot(db: &TestDatabase, claim_id: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "select to_jsonb(claim)::text from public.job_claims claim where id={}",
        q(claim_id)
    ))
    .await
}

async fn visible_offers(db: &TestDatabase, viewer: &str) -> Result<Vec<String>, QaError> {
    let offers = rpc(db, viewer, "job_offers()").await?;
    let arr = offers
        .as_array()
        .ok_or_else(|| QaError::new("job_offers() must return array"))?;
    arr.iter()
        .map(|row| {
            row["id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("offer missing id"))
        })
        .collect()
}

async fn assign_fixed(
    db: &TestDatabase,
    draft: &Draft,
    who: &str,
    fixed: &str,
) -> Result<Value, QaError> {
    let ver = job_version(db, draft).await?;
    rpc(
        db,
        who,
        &format!(
            "manual_assign_job_with_exception({},{},1,{ver},{})",
            q(&draft.job),
            q(fixed),
            q(&random_uuid()),
        ),
    )
    .await
}

async fn publish_offer(
    db: &TestDatabase,
    who: &str,
    draft: &Draft,
    expected: i64,
    request: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        &format!(
            "manage_job_offer({},'published',{expected},{},'{{}}'::jsonb)",
            q(&draft.job),
            q(request),
        ),
    )
    .await
}

#[tokio::test]
async fn db_staffed_course_publication() {
    if !qa::require_portal_test_mode("db_staffed_course_publication") {
        return;
    }

    with_default_test_database(
        "staffed_course_publication",
        |db: Arc<TestDatabase>| async move {
            let admin = random_uuid();
            let manager = random_uuid();
            let fixed = random_uuid();
            let peer = random_uuid();
            let observer = random_uuid();
            let company_user = random_uuid();
            let company = random_uuid();
            let template = random_uuid();

            let roles = [
                (admin.as_str(), "admin"),
                (manager.as_str(), "management"),
                (fixed.as_str(), "lecturer"),
                (peer.as_str(), "lecturer"),
                (observer.as_str(), "lecturer"),
                (company_user.as_str(), "client"),
            ];
            let users_sql = roles
                .iter()
                .map(|(id, _)| {
                    format!("({},{},now())", q(id), q(&format!("{id}@example.invalid")))
                })
                .collect::<Vec<_>>()
                .join(",");
            let roles_sql = roles
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "\n    insert into auth.users(id,email,email_confirmed_at) values\n      {users_sql};\n    insert into public.user_roles(user_id,role) values\n      {roles_sql};\n    insert into public.organisations(id,name) values ({},'Fictional customer');\n    insert into public.client_organisation_memberships(user_id,organisation_id)\n      values ({},{});\n    insert into public.course_templates(id,title) values ({},'Fictional course');\n  ",
                q(&company),
                q(&company_user),
                q(&company),
                q(&template),
            ))
            .await?;
            takeover_lecturer_fixtures(&db, &[&peer, &observer], true).await?;

            let full = create_draft(
                &db,
                &template,
                &company,
                "Fictional fully staffed course",
                "2062-02-01T10:00Z",
                None,
            )
            .await?;
            let open = create_draft(
                &db,
                &template,
                &company,
                "Fictional course needing a lecturer",
                "2062-03-01T10:00Z",
                None,
            )
            .await?;
            let company_draft = create_draft(
                &db,
                &template,
                &company,
                "Fictional company course needing content",
                "2062-04-01T10:00Z",
                Some(&company_user),
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select creation_origin from public.course_runs where id={}",
                    q(&company_draft.run)
                ))
                .await?,
                "company"
            );

            let full_assignment = assign_fixed(&db, &full, &manager, &fixed).await?;
            let company_assignment = assign_fixed(&db, &company_draft, &manager, &fixed).await?;
            for assignment in [&full_assignment, &company_assignment] {
                assert_eq!(assignment["status"], json!("confirmed"));
                let claim_id = assignment["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("assignment missing claim_id"))?;
                assert_eq!(
                    assigned_calendar(&db, claim_id)
                        .await?
                        .as_array()
                        .map(Vec::len),
                    Some(2)
                );
            }
            assert_eq!(visible_offers(&db, &peer).await?, Vec::<String>::new());
            assert_eq!(job_state(&db, &full).await?, "draft");
            assert_eq!(job_state(&db, &open).await?, "draft");
            assert_eq!(
                preview(&db, &manager, &full).await?["fully_staffed"],
                json!(true)
            );
            assert_eq!(
                preview(&db, &manager, &open).await?.get("fully_staffed"),
                None
            );
            assert_eq!(
                preview(&db, &manager, &company_draft).await?["content_ready"],
                json!(false)
            );

            let full_claim_id = full_assignment["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("full_assignment missing claim_id"))?;
            let full_snapshot = claim_snapshot(&db, full_claim_id).await?;
            let full_calendar = assigned_calendar(&db, full_claim_id).await?;
            let full_version = job_version(&db, &full).await?;
            let open_version = job_version(&db, &open).await?;
            let company_version = job_version(&db, &company_draft).await?;

            assert_rejects_with(
                publish_offer(&db, &peer, &full, full_version, &random_uuid()).await,
                "42501",
            );
            assert_rejects_with(
                publish_offer(&db, &manager, &company_draft, company_version, &random_uuid()).await,
                "company_offer_content_required",
            );
            assert_eq!(job_state(&db, &company_draft).await?, "draft");
            assert_rejects_with(
                publish_offer(&db, &manager, &full, full_version - 1, &random_uuid()).await,
                "40001",
            );

            let request = random_uuid();
            assert_eq!(
                publish_offer(&db, &admin, &full, full_version, &request).await?,
                json!(full.job)
            );
            assert_eq!(
                publish_offer(&db, &admin, &full, full_version, &request).await?,
                json!(full.job)
            );
            assert_eq!(
                publish_offer(&db, &manager, &open, open_version, &random_uuid()).await?,
                json!(open.job)
            );
            assert_eq!(job_state(&db, &full).await?, "filled");
            assert_eq!(job_state(&db, &open).await?, "published");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_runs where id in ({},{}) and published",
                    q(&full.run),
                    q(&open.run),
                ))
                .await?,
                "0"
            );
            assert_eq!(visible_offers(&db, &peer).await?, vec![open.job.clone()]);
            assert_rejects_with(
                rpc(&db, &peer, &format!("job_detail({})", q(&full.job))).await,
                "42501",
            );
            assert_eq!(
                rpc(&db, &fixed, &format!("job_detail({})", q(&full.job))).await?["id"],
                json!(full.job)
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where resource_id={} and action='job.lifecycle.published'",
                    q(&full.job)
                ))
                .await?,
                "1"
            );
            assert_eq!(claim_snapshot(&db, full_claim_id).await?, full_snapshot);
            assert_eq!(assigned_calendar(&db, full_claim_id).await?, full_calendar);

            let peer_details = rpc(&db, &peer, &format!("job_detail({})", q(&open.job))).await?;
            assert_eq!(peer_details["confirmed_count"], json!(0));
            assert_eq!(peer_details["open_positions"], json!(1));
            let open_terms_version = peer_details["terms_version"]
                .as_i64()
                .ok_or_else(|| QaError::new("peer_details.terms_version missing"))?;
            let peer_claim = rpc(
                &db,
                &peer,
                &format!(
                    "claim_job({},{},{open_terms_version})",
                    q(&open.job),
                    q(&random_uuid()),
                ),
            )
            .await?;
            assert_eq!(peer_claim["status"], json!("confirmed"));
            let peer_claim_id = peer_claim["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("peer_claim missing claim_id"))?;
            assert_eq!(
                assigned_calendar(&db, peer_claim_id)
                    .await?
                    .as_array()
                    .map(Vec::len),
                Some(2)
            );
            assert_eq!(job_state(&db, &open).await?, "filled");
            assert_eq!(visible_offers(&db, &observer).await?, Vec::<String>::new());
            assert_rejects_with(
                rpc(&db, &observer, &format!("job_detail({})", q(&open.job))).await,
                "42501",
            );
            assert_eq!(
                rpc(&db, &peer, &format!("job_detail({})", q(&open.job))).await?["id"],
                json!(open.job)
            );
            assert_eq!(assigned_calendar(&db, full_claim_id).await?, full_calendar);

            // An author who teaches the course has no reason to receive their own
            // announcement. That notification rule must not hide a valid assignment.
            let own = create_draft(
                &db,
                &template,
                &company,
                "Zero fee course",
                "2062-06-01T10:00Z",
                None,
            )
            .await?;
            db.sql(&format!(
                "\n    update public.profiles set active=false where id in ({},{});\n    update public.jobs set created_by={} where id={};\n    insert into public.personal_events(user_id,title,starts_at,ends_at)\n      values ({},'Conflicting second day','2062-06-02T10:30Z','2062-06-02T11:00Z');\n  ",
                q(&fixed),
                q(&observer),
                q(&peer),
                q(&own.job),
                q(&peer),
            ))
            .await?;
            db.actor(
                &admin,
                &format!("select public.set_job_commission({},5500,5500,100)", q(&own.job)),
            )
            .await?;
            assert_eq!(preview(&db, &admin, &own).await?["eligible"], json!(false));
            db.sql(&format!(
                "delete from public.personal_events where user_id={}",
                q(&peer)
            ))
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.matching_job_lecturers({})",
                    q(&own.job)
                ))
                .await?,
                "0"
            );
            assert_eq!(preview(&db, &admin, &own).await?["eligible"], json!(true));

            // Subject hints are useful for notifications but are not a takeover gate.
            let topic = random_uuid();
            db.sql(&format!(
                "insert into public.topics(id,kind,label_de,label_en) values({},'topic','Testthema','Test topic');\n    insert into public.job_requirements(job_id,topic_id) values({},{})",
                q(&topic),
                q(&own.job),
                q(&topic),
            ))
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select private.job_subject_matches({},{})",
                    q(&own.job),
                    q(&peer),
                ))
                .await?,
                "f"
            );
            assert_eq!(preview(&db, &admin, &own).await?["eligible"], json!(true));
            db.sql(&format!(
                "update public.documents set deleted_at=now() where owner_id={} and kind='cv'",
                q(&peer)
            ))
            .await?;
            assert_eq!(preview(&db, &admin, &own).await?["eligible"], json!(false));
            db.sql(&format!(
                "update public.documents set deleted_at=null where owner_id={} and kind='cv'",
                q(&peer)
            ))
            .await?;
            assert_eq!(preview(&db, &admin, &own).await?["eligible"], json!(true));

            let own_version = job_version(&db, &own).await?;
            publish_offer(&db, &admin, &own, own_version, &random_uuid()).await?;
            let terms = rpc(&db, &peer, &format!("job_detail({})", q(&own.job))).await?;
            let own_terms_version = terms["terms_version"]
                .as_i64()
                .ok_or_else(|| QaError::new("terms.terms_version missing"))?;
            let result = rpc(
                &db,
                &peer,
                &format!(
                    "claim_job({},{},{own_terms_version})",
                    q(&own.job),
                    q(&random_uuid()),
                ),
            )
            .await?;
            assert_eq!(result["status"], json!("confirmed"));
            let result_claim_id = result["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("result missing claim_id"))?;
            assert_eq!(
                claim_snapshot(&db, result_claim_id).await?["total_amount"].as_f64(),
                Some(0.0)
            );
            let ledger_amount = db
                .sql(&format!(
                    "select platform_total_amount from private.claim_revenue_ledger where claim_id={}",
                    q(result_claim_id)
                ))
                .await?;
            assert_eq!(ledger_amount.trim().parse::<f64>().ok(), Some(5500.0));

            println!(
                "PASS Preview checks all dates and CV, includes the author and permits a zero personal fee"
            );
            println!(
                "PASS staffed publication, staff scopes, retained calendars and single-lecturer claims"
            );
            Ok(())
        },
    )
    .await
    .expect("db_staffed_course_publication failed");
}
