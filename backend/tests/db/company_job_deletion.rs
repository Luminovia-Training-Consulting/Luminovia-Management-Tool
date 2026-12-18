//! Ported from `scripts/company-job-deletion-db-tests.mjs`.
//! Current company ownership and deletion-only projections on a disposable PostgreSQL
//! database. Auth claims are emulated here; native Auth/Edge/Storage acceptance is separate.

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;
use serde_json::{Value, json};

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

fn sorted_keys(val: &Value) -> Result<Vec<String>, QaError> {
    let obj = val
        .as_object()
        .ok_or_else(|| QaError::new(format!("expected JSON object, got {val}")))?;
    let mut keys: Vec<String> = obj.keys().cloned().collect();
    keys.sort();
    Ok(keys)
}

fn matches_preview_denial(err: &QaError) -> bool {
    let lower = err.message.to_ascii_lowercase();
    err.matches("42501")
        || lower.contains("denied")
        || lower.contains("authoriz")
        || lower.contains("authoris")
        || lower.contains("unavailable")
}

fn matches_denied(err: &QaError) -> bool {
    err.matches("42501") || err.message.to_ascii_lowercase().contains("denied")
}

#[allow(clippy::too_many_arguments)]
async fn create_job(
    db: &TestDatabase,
    template: &str,
    company: &str,
    other_company: &str,
    teacher: &str,
    run_org: Option<&str>,
    request_org: Option<&str>,
    commission_org: Option<&str>,
    historical: bool,
) -> Result<String, QaError> {
    let id = random_uuid();
    let run = run_org.map(|_| random_uuid());
    if let (Some(run_id), Some(r_org)) = (run.as_deref(), run_org) {
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id) values({},{},{});",
            q(run_id),
            q(template),
            q(r_org),
        ))
        .await?;
    }
    let run_sql = run.as_deref().map(q).unwrap_or_else(|| "null".to_owned());
    let status = if historical { "archived" } else { "draft" };
    db.sql(&format!(
        "insert into public.jobs(id,course_run_id,title,customer_name,created_by,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values({},{},'Fictional deletion target','Fictional company A',{},'online',{},50,50,'EUR','fixed_total','Private lecturer terms must not leave selector');",
        q(&id),
        run_sql,
        q(company),
        q(status),
    ))
    .await?;
    if let Some(req_org) = request_org {
        db.sql(&format!(
            "insert into private.client_course_requests(organisation_id,requested_by,client_id,payload,job_id,status)
      values({},{},{},'{{}}',{},'published');",
            q(req_org),
            q(other_company),
            q(&random_uuid()),
            q(&id),
        ))
        .await?;
    }
    if let Some(comm_org) = commission_org {
        db.sql(&format!(
            "insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode)
      values({},{},100,100,50,50,50,50,'EUR','legacy');",
            q(&id),
            q(comm_org),
        ))
        .await?;
    }
    if historical {
        db.sql(&format!(
            "insert into public.job_claims(job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version)
      values({},{},{},'confirmed',50,50,'EUR','fixed_total','Private accepted lecturer terms',1);",
            q(&id),
            q(teacher),
            q(&random_uuid()),
        ))
        .await?;
    }
    Ok(id)
}

async fn list_for_deletion(db: &TestDatabase, who: &str, aal: &str) -> Result<Vec<Value>, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            aal,
            "select coalesce(jsonb_agg(row),'[]') from public.company_jobs_for_deletion() row",
        )
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("expected array from company_jobs_for_deletion"))
}

#[allow(clippy::too_many_arguments)]
async fn read_history(
    db: &TestDatabase,
    who: &str,
    accepted_claim: &str,
    allocation: &str,
    claim_event: &str,
    accepted_run: &str,
    course_session: &str,
    template: &str,
    foreign_run: &str,
    foreign_claim: &str,
    foreign_allocation: &str,
    foreign_claim_event: &str,
    private_event: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "select jsonb_build_object(
    'claims',(select count(*) from public.job_claims where id={}),
    'sessions',(select count(*) from public.assignment_sessions where id={}),
    'events',(select count(*) from public.claim_events where id={}),
    'courses',(select count(*) from public.course_runs where id={}),
    'course_sessions',(select count(*) from public.course_sessions where id={}),
    'templates',(select count(*) from public.course_templates where id={}),
    'foreign_courses',(select count(*) from public.course_runs where id={}),
    'foreign_claims',(select count(*) from public.job_claims where id={}),
    'foreign_sessions',(select count(*) from public.assignment_sessions where id={}),
    'foreign_events',(select count(*) from public.claim_events where id={}),
    'private_events',(select count(*) from public.personal_events where id={}))",
            q(accepted_claim),
            q(allocation),
            q(claim_event),
            q(accepted_run),
            q(course_session),
            q(template),
            q(foreign_run),
            q(foreign_claim),
            q(foreign_allocation),
            q(foreign_claim_event),
            q(private_event),
        ),
    )
    .await
}

async fn read_titles(
    db: &TestDatabase,
    who: &str,
    accepted: &str,
    foreign: &str,
) -> Result<Vec<Value>, QaError> {
    let val = db
        .actor_json(
            who,
            &format!(
                "select public.assignment_job_titles(array[{},{},{}]::uuid[])",
                q(accepted),
                q(foreign),
                q(&random_uuid()),
            ),
        )
        .await?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("expected array from assignment_job_titles"))
}

async fn read_earnings(
    db: &TestDatabase,
    who: &str,
    all: &str,
    aal: &str,
) -> Result<Vec<Value>, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            aal,
            &format!(
                "select coalesce(jsonb_agg(row),'[]') from public.finance_earnings({all}) row"
            ),
        )
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("expected array from finance_earnings"))
}

async fn read_lifecycle(
    db: &TestDatabase,
    who: &str,
    id: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(who, aal, &format!("select public.job_lifecycle({})", q(id)))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn worker_sql(db: &TestDatabase, statement: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "begin;set local role service_role;set local request.jwt.claims='{{\"role\":\"service_role\"}}';{statement};commit;"
    ))
    .await
}

#[tokio::test]
async fn db_company_job_deletion() {
    if !qa::require_portal_test_mode("db_company_job_deletion") {
        return;
    }

    with_default_test_database("company_job_deletion", |db| async move {
        let mut checks = 0_usize;
        let company = random_uuid();
        let other_company = random_uuid();
        let teacher = random_uuid();
        let outsider = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id, email)
               values
    ({},'company-deletion-a@example.invalid'),
    ({},'company-deletion-b@example.invalid'),
    ({},'company-deletion-teacher@example.invalid'),
    ({},'company-deletion-outsider@example.invalid');
    insert into public.user_roles(user_id,role) values
    ({},'client'),({},'client'),({},'lecturer'),({},'lecturer');
    insert into public.organisations(id,name) values ({},'Fictional company A'),({},'Fictional company B');
    insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{}),({},{});
    insert into public.course_templates(id,title) values ({},'Fictional company deletion curriculum');",
            q(&company),
            q(&other_company),
            q(&teacher),
            q(&outsider),
            q(&company),
            q(&other_company),
            q(&teacher),
            q(&outsider),
            q(&org),
            q(&other_org),
            q(&company),
            q(&org),
            q(&other_company),
            q(&other_org),
            q(&template),
        ))
        .await?;

        let run_only = create_job(
            &db,
            &template,
            &company,
            &other_company,
            &teacher,
            Some(&org),
            None,
            None,
            false,
        )
        .await?;
        let request_only = create_job(
            &db,
            &template,
            &company,
            &other_company,
            &teacher,
            None,
            Some(&org),
            None,
            false,
        )
        .await?;
        let commission_only = create_job(
            &db,
            &template,
            &company,
            &other_company,
            &teacher,
            None,
            None,
            Some(&org),
            false,
        )
        .await?;
        let consistent = create_job(
            &db,
            &template,
            &company,
            &other_company,
            &teacher,
            Some(&org),
            Some(&org),
            Some(&org),
            false,
        )
        .await?;
        let foreign = create_job(
            &db,
            &template,
            &company,
            &other_company,
            &teacher,
            Some(&other_org),
            None,
            None,
            false,
        )
        .await?;
        let unowned = create_job(
            &db,
            &template,
            &company,
            &other_company,
            &teacher,
            None,
            None,
            None,
            false,
        )
        .await?;
        let conflict = create_job(
            &db,
            &template,
            &company,
            &other_company,
            &teacher,
            Some(&org),
            Some(&other_org),
            Some(&org),
            false,
        )
        .await?;
        let accepted = create_job(
            &db,
            &template,
            &company,
            &other_company,
            &teacher,
            Some(&other_org),
            None,
            None,
            true,
        )
        .await?;
        let own_accepted = create_job(
            &db,
            &template,
            &company,
            &other_company,
            &teacher,
            Some(&org),
            None,
            None,
            true,
        )
        .await?;

        let attachment = random_uuid();
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id)
    values({},{},{},'job_after','material',{},'Fictional restricted teaching notes.pdf','application/pdf',100,'clean',{});
    insert into public.chat_rooms(job_id,kind,title) values({},'lecturer_course','Fictional private lecturer room') on conflict(job_id) do nothing;
    insert into public.chat_members(room_id,user_id) select id,{} from public.chat_rooms where job_id={} on conflict do nothing;",
            q(&attachment),
            q(&other_company),
            q(&other_company),
            q(&accepted),
            q(&random_uuid()),
            q(&accepted),
            q(&teacher),
            q(&accepted),
        ))
        .await?;

        let accepted_claim = db
            .sql(&format!(
                "select id from public.job_claims where job_id={}",
                q(&accepted)
            ))
            .await?;
        let accepted_run = db
            .sql(&format!(
                "select course_run_id from public.jobs where id={}",
                q(&accepted)
            ))
            .await?;
        let foreign_run = db
            .sql(&format!(
                "select course_run_id from public.jobs where id={}",
                q(&foreign)
            ))
            .await?;
        let course_session = random_uuid();
        db.sql(&format!(
            "update public.course_runs set published=true where id={};
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values({},{},now()+interval '3 days',now()+interval '3 days 1 hour');",
            q(&accepted_run),
            q(&course_session),
            q(&accepted_run),
        ))
        .await?;

        let allocation = random_uuid();
        let foreign_claim = random_uuid();
        let foreign_allocation = random_uuid();
        let claim_event = random_uuid();
        let foreign_claim_event = random_uuid();
        let private_event = random_uuid();
        db.sql(&format!(
            "insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version)
    values({},{},{},{},'confirmed',50,50,'EUR','fixed_total','Unrelated lecturer accepted snapshot',1);
    insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values
    ({},{},{},now()+interval '3 days',now()+interval '3 days 1 hour'),
    ({},{},{},now()+interval '60 days',now()+interval '60 days 1 hour');
    insert into public.claim_events(id,claim_id,actor_id,event_type) values({},{},{},'confirmed'),({},{},{},'confirmed');
    insert into public.personal_events(id,user_id,title,starts_at,ends_at) values({},{},'Fictional personal appointment remains private',now()+interval '70 days',now()+interval '70 days 1 hour');",
            q(&foreign_claim),
            q(&foreign),
            q(&outsider),
            q(&random_uuid()),
            q(&allocation),
            q(&accepted_claim),
            q(&teacher),
            q(&foreign_allocation),
            q(&foreign_claim),
            q(&outsider),
            q(&claim_event),
            q(&accepted_claim),
            q(&teacher),
            q(&foreign_claim_event),
            q(&foreign_claim),
            q(&outsider),
            q(&private_event),
            q(&teacher),
        ))
        .await?;

        let readable_history = json!({
            "claims": 1,
            "sessions": 1,
            "events": 1,
            "courses": 1,
            "course_sessions": 1,
            "templates": 1,
            "foreign_courses": 0,
            "foreign_claims": 0,
            "foreign_sessions": 0,
            "foreign_events": 0,
            "private_events": 1,
        });

        // Check 1
        {
            let rows = list_for_deletion(&db, &company, "aal1").await?;
            let mut actual_ids: Vec<String> = rows
                .iter()
                .filter_map(|x| x["id"].as_str().map(str::to_owned))
                .collect();
            actual_ids.sort();
            let mut expected_ids = vec![
                run_only.clone(),
                request_only.clone(),
                commission_only.clone(),
                consistent.clone(),
                own_accepted.clone(),
            ];
            expected_ids.sort();
            assert_eq!(actual_ids, expected_ids);
            let mut expected_row_keys = vec![
                "id".to_owned(),
                "title".to_owned(),
                "organisation_id".to_owned(),
                "organisation_name".to_owned(),
                "can_delete".to_owned(),
            ];
            expected_row_keys.sort();
            for row in &rows {
                assert_eq!(sorted_keys(row)?, expected_row_keys);
                assert_eq!(row["organisation_id"], json!(org));
                assert_eq!(row["can_delete"], json!(true));
            }
            let other = list_for_deletion(&db, &other_company, "aal1").await?;
            let mut other_ids: Vec<String> = other
                .iter()
                .filter_map(|x| x["id"].as_str().map(str::to_owned))
                .collect();
            other_ids.sort();
            let mut expected_other_ids = vec![foreign.clone(), accepted.clone()];
            expected_other_ids.sort();
            assert_eq!(other_ids, expected_other_ids);
            assert!(!serde_json::to_string(&rows)?.contains("Private"));
            assert!(
                !db.actor_with_aal(&company, "aal1", "select public.get_my_permissions()")
                    .await?
                    .contains("jobs.manage")
            );
            checks += 1;
            println!("PASS Only consistent current company ownership appears; creator and display names grant no rights");
        }

        // Check 2
        {
            for id in [&foreign, &accepted, &unowned, &conflict, &random_uuid()] {
                let err = db
                    .actor_with_aal(
                        &company,
                        "aal1",
                        &format!("select public.deletion_preview('job',{})", q(id)),
                    )
                    .await
                    .expect_err("expected preview denial");
                assert!(matches_preview_denial(&err), "{err}");
            }
            let rows = list_for_deletion(&db, &company, "aal1").await?;
            assert_eq!(rows.len(), 5);
            assert!(rows.iter().all(|row| row["can_delete"] == json!(true)));
            let run_only_preview: Value = serde_json::from_str(
                &db.actor_with_aal(
                    &company,
                    "aal1",
                    &format!("select public.deletion_preview('job',{})", q(&run_only)),
                )
                .await?,
            )?;
            assert_eq!(run_only_preview["can_confirm"], json!(true));
            checks += 1;
            println!("PASS Forged, missing and conflicting job IDs cannot obtain company deletion previews");
        }

        // Check 3
        {
            let allowed: Value = serde_json::from_str(
                &db.actor_with_aal(
                    &company,
                    "aal1",
                    &format!("select public.deletion_preview('job',{})", q(&consistent)),
                )
                .await?,
            )?;
            assert_eq!(allowed["can_confirm"], json!(true));
            assert_eq!(allowed["blockers"], json!([]));
            assert!(
                allowed["counts"]["private.client_request_revisions"]
                    .as_i64()
                    .unwrap_or(0)
                    > 0
            );
            let blocked: Value = serde_json::from_str(
                &db.actor_with_aal(
                    &company,
                    "aal1",
                    &format!("select public.deletion_preview('job',{})", q(&own_accepted)),
                )
                .await?,
            )?;
            assert_eq!(blocked["can_confirm"], json!(false));
            assert!(
                !blocked["blockers"]
                    .as_array()
                    .is_none_or(Vec::is_empty)
            );
            let blocked_plan_id = blocked["plan_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing blocked.plan_id"))?;
            let err = db
                .actor_with_aal(
                    &company,
                    "aal1",
                    &format!(
                        "select public.deletion_confirm({},{},'DELETE')",
                        q(blocked_plan_id),
                        q(&random_uuid())
                    ),
                )
                .await
                .expect_err("expected protected dependencies error");
            assert!(
                err.matches("23503")
                    || err
                        .message
                        .to_ascii_lowercase()
                        .contains("protected dependencies"),
                "{err}"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.jobs where id={}",
                    q(&own_accepted)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_claims where job_id={}",
                    q(&own_accepted)
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Own unclaimed request/commission job can be previewed; accepted history remains protected");
        }

        // Check 4
        {
            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where user_id={};",
                q(&company)
            ))
            .await?;
            assert_eq!(list_for_deletion(&db, &company, "aal1").await?, Vec::<Value>::new());
            let err = db
                .actor_with_aal(
                    &company,
                    "aal1",
                    &format!("select public.deletion_preview('job',{})", q(&run_only)),
                )
                .await
                .expect_err("expected preview denial after membership removal");
            assert!(matches_preview_denial(&err), "{err}");

            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=null where user_id={};update public.profiles set active=false where id={};",
                q(&company),
                q(&company)
            ))
            .await?;
            assert_eq!(list_for_deletion(&db, &company, "aal1").await?, Vec::<Value>::new());

            db.sql(&format!(
                "update public.profiles set active=true where id={};update public.organisations set archived_at=now() where id={};",
                q(&company),
                q(&org)
            ))
            .await?;
            assert_eq!(list_for_deletion(&db, &company, "aal1").await?, Vec::<Value>::new());

            db.sql(&format!(
                "update public.organisations set archived_at=null where id={};delete from public.user_roles where user_id={};insert into public.user_roles(user_id,role) values({},'guest');",
                q(&org),
                q(&company),
                q(&company)
            ))
            .await?;
            assert_eq!(list_for_deletion(&db, &company, "aal1").await?, Vec::<Value>::new());

            db.sql(&format!(
                "delete from public.user_roles where user_id={};insert into public.user_roles(user_id,role) values({},'client');update public.client_organisation_memberships set removed_at=null where user_id={};",
                q(&company),
                q(&company),
                q(&company)
            ))
            .await?;
            assert_eq!(list_for_deletion(&db, &company, "aal1").await?.len(), 5);
            checks += 1;
            println!("PASS Existing tokens lose deletion targets after membership, role, activation or organisation revocation");
        }

        // Check 5
        {
            let h = read_history(
                &db,
                &teacher,
                &accepted_claim,
                &allocation,
                &claim_event,
                &accepted_run,
                &course_session,
                &template,
                &foreign_run,
                &foreign_claim,
                &foreign_allocation,
                &foreign_claim_event,
                &private_event,
            )
            .await?;
            assert_json_eq(&h, &readable_history);
            let teacher_titles: Vec<String> = read_titles(&db, &teacher, &accepted, &foreign)
                .await?
                .into_iter()
                .filter_map(|row| row["id"].as_str().map(str::to_owned))
                .collect();
            assert_eq!(teacher_titles, vec![accepted.clone()]);

            let prior_earnings = read_earnings(&db, &teacher, "false", "aal1")
                .await?
                .into_iter()
                .find(|row| row["claim_id"].as_str() == Some(accepted_claim.as_str()))
                .ok_or_else(|| QaError::new("missing prior earnings row"))?;
            assert_json_eq(&prior_earnings["amount"], &json!(50));
            assert_json_eq(&prior_earnings["total_amount"], &json!(50));

            let dashboard_before = db
                .actor_json(&teacher, "select public.job_dashboard()")
                .await?;
            assert_eq!(
                dashboard_before["next_assignments"]
                    .as_array()
                    .map(Vec::len),
                Some(1)
            );
            assert_eq!(
                dashboard_before["next_assignments"][0]["job"]["id"],
                json!(accepted)
            );

            assert_eq!(
                db.actor(
                    &teacher,
                    &format!("select count(*) from public.jobs where id={}", q(&accepted))
                )
                .await?,
                "1"
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.documents where id={}",
                        q(&attachment)
                    )
                )
                .await?,
                "1"
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.chat_rooms where job_id={}",
                        q(&accepted)
                    )
                )
                .await?,
                "1"
            );
            assert!(
                db.actor_json(&teacher, "select public.job_offers()")
                    .await?
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|x| x["id"] == json!(accepted)))
            );
            assert_eq!(
                db.actor_json(
                    &teacher,
                    &format!("select public.job_lifecycle({})", q(&accepted))
                )
                .await?["can_manage"],
                json!(false)
            );

            db.sql(&format!(
                "delete from public.user_roles where user_id={};insert into public.user_roles(user_id,role) values({},'client');insert into public.client_organisation_memberships(user_id,organisation_id) values({},{});",
                q(&teacher),
                q(&teacher),
                q(&teacher),
                q(&org)
            ))
            .await?;

            assert_eq!(
                db.actor(
                    &teacher,
                    &format!("select count(*) from public.jobs where id={}", q(&accepted))
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.documents where id={}",
                        q(&attachment)
                    )
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.chat_rooms where job_id={}",
                        q(&accepted)
                    )
                )
                .await?,
                "0"
            );
            assert!(
                !db.actor_json(&teacher, "select public.job_offers()")
                    .await?
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|x| x["id"] == json!(accepted)))
            );
            let err = db
                .actor(
                    &teacher,
                    &format!("select public.job_lifecycle({})", q(&accepted)),
                )
                .await
                .expect_err("expected job_lifecycle denial after role switch");
            assert!(matches_denied(&err), "{err}");
            assert!(
                !serde_json::to_string(&list_for_deletion(&db, &teacher, "aal1").await?)?
                    .contains(&accepted)
            );

            let mut expected_empty_history = readable_history.clone();
            for key in [
                "claims",
                "sessions",
                "events",
                "courses",
                "course_sessions",
                "templates",
            ] {
                expected_empty_history[key] = json!(0);
            }
            let h_after = read_history(
                &db,
                &teacher,
                &accepted_claim,
                &allocation,
                &claim_event,
                &accepted_run,
                &course_session,
                &template,
                &foreign_run,
                &foreign_claim,
                &foreign_allocation,
                &foreign_claim_event,
                &private_event,
            )
            .await?;
            assert_json_eq(&h_after, &expected_empty_history);
            assert_eq!(
                read_titles(&db, &teacher, &accepted, &foreign).await?,
                Vec::<Value>::new()
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.job_claims where job_id={}",
                        q(&own_accepted)
                    )
                )
                .await?,
                "0"
            );
            let err = db
                .actor(&teacher, "select public.job_dashboard()")
                .await
                .expect_err("expected job_dashboard denial after role switch");
            assert!(matches_denied(&err), "{err}");
            for all in ["false", "true", "null"] {
                let err = read_earnings(&db, &teacher, all, "aal1")
                    .await
                    .expect_err("expected finance_earnings 42501");
                assert!(err.matches("42501"), "{err}");
            }
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.job_claims where id={}",
                        q(&random_uuid())
                    )
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_claims where id={} and amount=50 and total_amount=50",
                    q(&accepted_claim)
                ))
                .await?,
                "1"
            );
            let err = db
                .actor(
                    &teacher,
                    &format!("select public.job_detail({})", q(&accepted)),
                )
                .await
                .expect_err("expected job_detail denial");
            assert!(matches_denied(&err), "{err}");
            assert_eq!(
                db.actor(
                    &company,
                    &format!("select count(*) from public.jobs where id={}", q(&run_only))
                )
                .await?,
                "0"
            );

            db.sql(&format!(
                "delete from public.user_roles where user_id={};insert into public.user_roles(user_id,role) values({},'lecturer');",
                q(&teacher),
                q(&teacher)
            ))
            .await?;
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!("select count(*) from public.jobs where id={}", q(&accepted))
                )
                .await?,
                "1"
            );
            let h_restored = read_history(
                &db,
                &teacher,
                &accepted_claim,
                &allocation,
                &claim_event,
                &accepted_run,
                &course_session,
                &template,
                &foreign_run,
                &foreign_claim,
                &foreign_allocation,
                &foreign_claim_event,
                &private_event,
            )
            .await?;
            assert_json_eq(&h_restored, &readable_history);
            let restored_titles: Vec<String> = read_titles(&db, &teacher, &accepted, &foreign)
                .await?
                .into_iter()
                .filter_map(|row| row["id"].as_str().map(str::to_owned))
                .collect();
            assert_eq!(restored_titles, vec![accepted.clone()]);
            let restored_earnings = read_earnings(&db, &teacher, "false", "aal1")
                .await?
                .into_iter()
                .find(|row| row["claim_id"].as_str() == Some(accepted_claim.as_str()))
                .ok_or_else(|| QaError::new("missing restored earnings row"))?;
            assert_json_eq(&restored_earnings, &prior_earnings);
            checks += 1;
            println!("PASS Current lecturers retain accepted history; switching to company removes historical staff/net read routes");
        }

        // Check 6
        {
            let flags = db
                .sql_json(
                    "select jsonb_build_object(
      'wrapper_definer',(select prosecdef from pg_proc where oid='public.company_jobs_for_deletion()'::regprocedure),
      'anon_execute',has_function_privilege('anon','public.company_jobs_for_deletion()','EXECUTE'),
      'helper_execute',has_function_privilege('authenticated','private.deletion_can_manage_job(uuid)','EXECUTE'),
      'insert',has_table_privilege('authenticated','public.jobs','INSERT'),
      'update',has_table_privilege('authenticated','public.jobs','UPDATE'),
      'delete',has_table_privilege('authenticated','public.jobs','DELETE'));",
                )
                .await?;
            assert!(
                flags
                    .as_object()
                    .ok_or_else(|| QaError::new("expected flags object"))?
                    .values()
                    .all(|v| v == &json!(false))
            );
            let err = db
                .actor(
                    &company,
                    &format!("delete from public.jobs where id={}", q(&run_only)),
                )
                .await
                .expect_err("expected delete permission denied");
            assert!(
                err.matches("42501")
                    || err
                        .message
                        .to_ascii_lowercase()
                        .contains("permission denied"),
                "{err}"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.jobs where id={}",
                    q(&run_only)
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Projection uses invoker wrappers and never grants direct job mutations or helper execution");
        }

        // Check 7
        {
            let preview: Value = serde_json::from_str(
                &db.actor_with_aal(
                    &company,
                    "aal1",
                    &format!("select public.deletion_preview('job',{})", q(&consistent)),
                )
                .await?,
            )?;
            assert_eq!(preview["can_confirm"], json!(true));
            let plan_id = preview["plan_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing plan_id"))?;
            let operation: Value = serde_json::from_str(
                &db.actor_with_aal(
                    &company,
                    "aal1",
                    &format!(
                        "select public.deletion_confirm({},{},'DELETE')",
                        q(plan_id),
                        q(&random_uuid())
                    ),
                )
                .await?,
            )?;
            let operation_id = operation["operation_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing operation_id"))?;
            let permit: Value = serde_json::from_str(
                &db.actor_with_aal(
                    &company,
                    "aal1",
                    &format!("select public.deletion_execution({})", q(operation_id)),
                )
                .await?,
            )?;
            let permit_id = permit["permit_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing permit_id"))?;

            let work: Value = serde_json::from_str(
                &worker_sql(
                    &db,
                    &format!(
                        "select public._deletion_work({},{})",
                        q(operation_id),
                        q(permit_id)
                    ),
                )
                .await?,
            )?;
            assert_eq!(work["objects"], json!([]));
            assert_eq!(work["pending_uploads"], json!(0));
            worker_sql(
                &db,
                &format!(
                    "select public._deletion_apply({},{})",
                    q(operation_id),
                    q(permit_id)
                ),
            )
            .await?;
            let done: Value = serde_json::from_str(
                &worker_sql(
                    &db,
                    &format!(
                        "select public._deletion_complete({},{},true,true)",
                        q(operation_id),
                        q(permit_id)
                    ),
                )
                .await?,
            )?;
            assert_eq!(done["status"], json!("completed"));
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.jobs where id={}",
                    q(&consistent)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.client_course_requests where job_id={}",
                    q(&consistent)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.job_commission_offers where job_id={}",
                    q(&consistent)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.jobs where id in({},{},{})",
                    q(&foreign),
                    q(&accepted),
                    q(&own_accepted)
                ))
                .await?,
                "3"
            );
            checks += 1;
            println!("PASS Confirmed company deletion physically removes only its own unclaimed job and operational links");
        }

        // Check 8
        {
            let admin = random_uuid();
            let peer_admin = random_uuid();
            let manager = random_uuid();
            let senior = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values
      ({},'company-budget-admin@example.invalid'),({},'company-budget-peer-admin@example.invalid'),
      ({},'company-budget-management@example.invalid'),({},'company-budget-senior@example.invalid');
      insert into public.user_roles(user_id,role) values({},'admin'),({},'admin'),({},'management'),({},'senior_lecturer');",
                q(&admin),
                q(&peer_admin),
                q(&manager),
                q(&senior),
                q(&admin),
                q(&peer_admin),
                q(&manager),
                q(&senior),
            ))
            .await?;

            let role_priced = create_job(
                &db,
                &template,
                &company,
                &other_company,
                &teacher,
                Some(&org),
                None,
                Some(&org),
                false,
            )
            .await?;
            let legacy = create_job(
                &db,
                &template,
                &company,
                &other_company,
                &teacher,
                None,
                None,
                None,
                false,
            )
            .await?;
            db.sql(&format!(
                "update public.jobs set status='published',capacity_basis='per_position' where id in({},{});
      update public.jobs set amount=91.37,total_amount=91.37 where id={};
      update private.job_commission_offers set pricing_mode='role_split',gross_amount=100.01,gross_total_amount=100.01,
      regular_percent=37,senior_percent=73,policy_version=1 where job_id={};",
                q(&role_priced),
                q(&legacy),
                q(&legacy),
                q(&role_priced),
            ))
            .await?;

            let mut fields: Vec<String> = [
                "version",
                "capacity",
                "capacity_basis",
                "confirmed_count",
                "open_positions",
                "can_set_capacity",
                "gross_budget",
                "max_net_budget",
                "can_manage",
                "can_assign_unpublished",
                "can_edit",
                "can_duplicate",
                "can_edit_course_details",
                "can_edit_metadata",
                "replaceable_claim_ids",
                "can_edit_dispatch",
                "can_edit_schedule",
                "can_reassign_company",
                "class_id",
                "class_name",
                "dispatch_contact",
                "meeting_url",
                "organisation_id",
                "claims",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect();
            fields.sort();

            for (who, aal, privileged) in [
                (&admin, "aal1", true),
                (&peer_admin, "aal1", true),
                (&manager, "aal1", false),
                (&teacher, "aal1", false),
                (&senior, "aal1", false),
            ] {
                let current = read_lifecycle(&db, who, &role_priced, aal).await?;
                assert_eq!(sorted_keys(&current)?, fields);
                assert_eq!(current["capacity"], json!(1));
                assert_eq!(current["can_assign_unpublished"], json!(false));
                if privileged {
                    assert_json_eq(&current["gross_budget"], &json!(100.01));
                    assert_json_eq(&current["max_net_budget"], &json!(100.01));
                } else {
                    assert_eq!(current["gross_budget"], Value::Null);
                    assert_eq!(current["max_net_budget"], Value::Null);
                }
                assert_eq!(current["claims"], json!([]));
                let expected_org = if who == &admin || who == &peer_admin || who == &manager {
                    json!(org)
                } else {
                    Value::Null
                };
                assert_eq!(current["organisation_id"], expected_org);
                for field in ["class_id", "class_name", "dispatch_contact", "meeting_url"] {
                    assert_eq!(current[field], Value::Null, "{field}");
                }

                let old = read_lifecycle(&db, who, &legacy, aal).await?;
                assert_eq!(sorted_keys(&old)?, fields);
                assert_json_eq(&old["max_net_budget"], &json!(91.37));
                assert_eq!(old["gross_budget"], Value::Null);
            }

            assert_eq!(
                db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select count(*) from public.job_claims where id={}",
                        q(&accepted_claim)
                    )
                )
                .await?,
                "1"
            );
            assert_eq!(
                db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select count(*) from public.assignment_sessions where id={}",
                        q(&allocation)
                    )
                )
                .await?,
                "0"
            );
            assert!(
                read_earnings(&db, &manager, "true", "aal1")
                    .await?
                    .iter()
                    .any(|row| row["claim_id"].as_str() == Some(accepted_claim.as_str()))
            );
            assert_eq!(
                read_earnings(&db, &manager, "false", "aal1").await?,
                Vec::<Value>::new()
            );

            let own_dispatch = read_lifecycle(&db, &company, &role_priced, "aal1").await?;
            assert_eq!(sorted_keys(&own_dispatch)?, fields);
            assert_eq!(own_dispatch["organisation_id"], json!(org));
            assert_eq!(own_dispatch["can_edit_dispatch"], json!(true));
            assert_eq!(own_dispatch["can_manage"], json!(false));
            assert_eq!(own_dispatch["gross_budget"], Value::Null);
            assert_eq!(own_dispatch["max_net_budget"], Value::Null);
            assert_eq!(own_dispatch["claims"], json!([]));

            let err = read_lifecycle(&db, &other_company, &role_priced, "aal1")
                .await
                .expect_err("expected lifecycle denial for otherCompany");
            assert!(matches_denied(&err), "{err}");

            let public_rate = db
                .sql_json(&format!(
                    "select jsonb_build_object('amount',amount,'total_amount',total_amount) from public.jobs where id={}",
                    q(&role_priced)
                ))
                .await?;
            assert_json_eq(&public_rate, &json!({ "amount": 0, "total_amount": 0 }));

            let projected = list_for_deletion(&db, &company, "aal1")
                .await?
                .into_iter()
                .find(|row| row["id"].as_str() == Some(role_priced.as_str()))
                .ok_or_else(|| QaError::new("expected projected row for rolePriced"))?;
            let mut expected_proj_keys = vec![
                "id".to_owned(),
                "title".to_owned(),
                "organisation_id".to_owned(),
                "organisation_name".to_owned(),
                "can_delete".to_owned(),
            ];
            expected_proj_keys.sort();
            assert_eq!(sorted_keys(&projected)?, expected_proj_keys);

            checks += 1;
            println!("PASS Current lifecycle retains captured maximum-net budgets and exact role redaction");
        }

        println!("\n{checks} company deletion isolation PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_company_job_deletion failed");
}
