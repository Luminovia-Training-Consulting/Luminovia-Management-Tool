//! Ported from `scripts/company-course-assignments-db-tests.mjs`.
//! Check company course-to-assignment navigation and redaction on native PostgreSQL.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

struct CourseEntry {
    title: &'static str,
    status: &'static str,
    owner: String,
    run: String,
    job: String,
    claim: Option<String>,
    archived: bool,
    started: bool,
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

async fn read(
    db: &TestDatabase,
    who: &str,
    name: &str,
    target: &str,
    method: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "set local request.path='/rpc/{name}';
             set local request.method={};
             select public.require_portal_access();
             select public.{name}({});",
            q(method),
            q(target),
        ),
    )
    .await
}

async fn assignments(
    db: &TestDatabase,
    courses: &BTreeMap<&'static str, CourseEntry>,
    key: &str,
    who: &str,
) -> Result<Value, QaError> {
    let value = read(
        db,
        who,
        "company_course_assignments",
        &courses[key].run,
        "GET",
    )
    .await?;
    ContractValidator::portal().validate_path_response(
        "/rest/v1/rpc/company_course_assignments",
        "get",
        200,
        &value,
    )?;
    Ok(value)
}

fn projected(courses: &BTreeMap<&'static str, CourseEntry>, key: &str, actionable: bool) -> Value {
    let entry = &courses[key];
    json!([
        {
            "id": entry.job,
            "title": entry.title,
            "can_request_change": actionable,
        }
    ])
}

#[tokio::test]
async fn db_company_course_assignments() {
    if !qa::require_portal_test_mode("db_company_course_assignments") {
        return;
    }

    with_default_test_database("company_course_assignments", |db| async move {
        let admin = random_uuid();
        let client = random_uuid();
        let outsider = random_uuid();
        let lecturer = random_uuid();
        let company = random_uuid();
        let foreign_company = random_uuid();
        let template = random_uuid();

        let accounts = [
            (&admin, "admin"),
            (&client, "client"),
            (&outsider, "client"),
            (&lecturer, "lecturer"),
        ];

        let specs = [
            ("own", "Fictional assigned course", "filled", true, &company, false, false),
            ("foreign", "Fictional other company", "filled", false, &foreign_company, false, false),
            ("draft", "Fictional unassigned offer", "draft", false, &company, false, false),
            ("archivedJob", "Fictional archived offer", "archived", true, &company, false, false),
            ("archivedCourse", "Fictional archived course", "filled", true, &company, true, false),
            ("started", "Fictional started course", "filled", true, &company, false, true),
            ("ambiguous", "Fictional ambiguous ownership", "draft", false, &company, false, false),
            ("ledger", "Fictional mismatched booked company", "filled", true, &company, false, false),
        ];

        let ordered_keys: Vec<&'static str> = specs.iter().map(|s| s.0).collect();
        let mut courses: BTreeMap<&'static str, CourseEntry> = BTreeMap::new();
        for (key, title, status, has_claim, owner, archived, started) in specs {
            courses.insert(
                key,
                CourseEntry {
                    title,
                    status,
                    owner: (*owner).clone(),
                    run: random_uuid(),
                    job: random_uuid(),
                    claim: has_claim.then(random_uuid),
                    archived,
                    started,
                },
            );
        }

        let users_sql = accounts
            .iter()
            .enumerate()
            .map(|(index, (id, role))| {
                let email = format!("fictional-course-{role}-{index}@example.invalid");
                format!("({},{},now())", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        let roles_sql = accounts
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let runs_sql = ordered_keys
            .iter()
            .map(|k| {
                let c = &courses[k];
                format!(
                    "({},{},{},{})",
                    q(&c.run),
                    q(&template),
                    q(&c.owner),
                    if c.archived { "now()" } else { "null" }
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let jobs_sql = ordered_keys
            .iter()
            .map(|k| {
                let c = &courses[k];
                format!(
                    "({},{},{},'Fictional company','online',{},100,100,'EUR','fixed_total','Private accepted terms',{})",
                    q(&c.job),
                    q(&c.run),
                    q(c.title),
                    q(c.status),
                    q(&admin),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let claimed: Vec<&CourseEntry> = ordered_keys
            .iter()
            .map(|k| &courses[k])
            .filter(|c| c.claim.is_some())
            .collect();
        let claims_sql = claimed
            .iter()
            .map(|c| {
                let claim_id = c.claim.as_deref().expect("filtered claim");
                format!(
                    "({},{},{},{},'confirmed',100,100,'EUR','fixed_total','Private accepted terms',1)",
                    q(claim_id),
                    q(&c.job),
                    q(&lecturer),
                    q(&random_uuid()),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let sessions_sql = claimed
            .iter()
            .enumerate()
            .map(|(index, c)| {
                let claim_id = c.claim.as_deref().expect("filtered claim");
                let offset = if c.started { -20 } else { 20 } + index as i64;
                format!(
                    "({},{},now()+interval '{} days',now()+interval '{} days 1 hour')",
                    q(claim_id),
                    q(&lecturer),
                    offset,
                    offset,
                )
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)
              values {users_sql};
             insert into public.user_roles(user_id,role)
              values {roles_sql};
             insert into public.organisations(id,name)
              values ({company},'Fictional company'),({foreign_company},'Fictional other company');
             insert into public.client_organisation_memberships(user_id,organisation_id)
              values ({client},{company}),({outsider},{foreign_company});
             insert into public.course_templates(id,title) values ({template},'Fictional course template');
             insert into public.course_runs(id,template_id,organisation_id,archived_at)
              values {runs_sql};
             insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,
              amount,total_amount,currency,rate_unit,terms,created_by)
              values {jobs_sql};
             insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,
              amount,total_amount,currency,rate_unit,terms,terms_version)
              values {claims_sql};
             insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
              values {sessions_sql};
             insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,
              platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
              values ({ambiguous_job},{foreign_company},200,200,50,100,100,100,'EUR');
             insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,
              gross_amount,gross_total_amount,platform_percent,platform_total_amount,
              lecturer_net_amount,lecturer_net_total_amount,currency)
              values ({ledger_claim},{ledger_job},{foreign_company},{lecturer},
                200,200,50,100,100,100,'EUR');",
            company = q(&company),
            foreign_company = q(&foreign_company),
            client = q(&client),
            outsider = q(&outsider),
            template = q(&template),
            ambiguous_job = q(&courses["ambiguous"].job),
            ledger_claim = q(courses["ledger"].claim.as_deref().expect("ledger claim")),
            ledger_job = q(&courses["ledger"].job),
            lecturer = q(&lecturer),
        ))
        .await?;

        assert_eq!(
            assignments(&db, &courses, "own", &client).await?,
            projected(&courses, "own", true)
        );
        assert_eq!(
            read(&db, &client, "company_course_assignments", &courses["own"].run, "POST").await?,
            projected(&courses, "own", true)
        );
        assert_eq!(
            assignments(&db, &courses, "draft", &client).await?,
            projected(&courses, "draft", false)
        );
        assert_eq!(
            assignments(&db, &courses, "archivedJob", &client).await?,
            projected(&courses, "archivedJob", false)
        );
        assert_eq!(
            assignments(&db, &courses, "archivedCourse", &client).await?,
            projected(&courses, "archivedCourse", false)
        );
        assert_eq!(
            assignments(&db, &courses, "started", &client).await?,
            projected(&courses, "started", false)
        );
        assert_eq!(
            assignments(&db, &courses, "ledger", &client).await?,
            projected(&courses, "ledger", false)
        );
        assert_eq!(
            assignments(&db, &courses, "ambiguous", &client).await?,
            json!([])
        );
        assert_rejects(
            assignments(&db, &courses, "foreign", &client).await,
            "42501",
        );
        assert_rejects(
            assignments(&db, &courses, "own", &outsider).await,
            "42501",
        );
        assert_rejects(
            assignments(&db, &courses, "own", &admin).await,
            "42501",
        );
        assert_eq!(
            assignments(&db, &courses, "foreign", &outsider).await?,
            projected(&courses, "foreign", false)
        );

        let detail = read(&db, &client, "job_detail", &courses["own"].job, "GET").await?;
        assert_eq!(detail["id"], courses["own"].job);
        assert_eq!(detail["dispatch_only"], true);
        assert_eq!(detail["amount"], Value::Null);
        assert_eq!(detail["total_amount"], Value::Null);
        assert_eq!(detail["terms"], "");
        assert_rejects(
            read(&db, &client, "job_detail", &courses["ambiguous"].job, "GET").await,
            "42501",
        );
        assert_eq!(
            db.actor(
                &client,
                &format!("select count(*) from public.jobs where id={}", q(&courses["own"].job)),
            )
            .await?,
            "0"
        );

        db.sql(&format!(
            "insert into private.company_premium_settings(organisation_id,enabled) values ({},true)",
            q(&company),
        ))
        .await?;
        assert_eq!(
            assignments(&db, &courses, "own", &client).await?,
            projected(&courses, "own", true)
        );
        db.actor_with_aal(
            &admin,
            "aal2",
            "select public.set_platform_lms_enabled(false,0)",
        )
        .await?;
        assert_eq!(
            assignments(&db, &courses, "own", &client).await?,
            projected(&courses, "own", true)
        );
        assert_eq!(
            read(&db, &client, "job_detail", &courses["own"].job, "GET").await?["id"],
            courses["own"].job
        );
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()
             where user_id={} and organisation_id={}",
            q(&client),
            q(&company),
        ))
        .await?;
        assert_rejects(
            assignments(&db, &courses, "own", &client).await,
            "42501",
        );
        assert_rejects(
            db.sql(&format!(
                "set role anon; select public.company_course_assignments({})",
                q(&courses["own"].run),
            ))
            .await,
            "42501",
        );
        println!(
            "PASS company assignment list, exact request eligibility, archive history, redaction, GET/POST and live tenant revocation"
        );
        Ok(())
    })
    .await
    .expect("db_company_course_assignments failed");
}
