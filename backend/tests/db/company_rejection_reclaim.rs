//! Ported from `scripts/company-rejection-reclaim-db-tests.mjs`.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn parse_rejections(raw: &str) -> Result<Vec<Value>, QaError> {
    let val: Value = serde_json::from_str(raw)?;
    rpc_response("company_rejected_lecturers", 200, &val)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("expected JSON array from company_rejected_lecturers"))
}

async fn claim_job(
    db: &TestDatabase,
    user: &str,
    job: &str,
    request_key: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        user,
        &format!("select public.claim_job({},{},1)", q(job), q(request_key)),
    )
    .await
}

#[tokio::test]
async fn db_company_rejection_reclaim() {
    if !qa::require_portal_test_mode("db_company_rejection_reclaim") {
        return;
    }

    with_default_test_database("company_reclaim", |db| async move {
        let company = random_uuid();
        let outsider = random_uuid();
        let teacher = random_uuid();
        let other = random_uuid();
        let org = random_uuid();
        let foreign = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();
        let key = random_uuid();

        let users_values = [&company, &outsider, &teacher, &other]
            .iter()
            .map(|id| format!("('{id}','{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
               values {users_values};
 insert into public.user_roles(user_id,role) values('{company}','client'),('{outsider}','client'),('{teacher}','lecturer'),('{other}','lecturer');
 insert into public.organisations(id,name) values('{org}','Fictional company'),('{foreign}','Fictional other company');
 insert into public.client_organisation_memberships(user_id,organisation_id) values('{company}','{org}'),('{outsider}','{foreign}');
 insert into public.course_templates(id,title) values('{template}','Fictional course');
 insert into public.course_runs(id,template_id,organisation_id) values('{run}','{template}','{org}');
 insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,capacity,capacity_basis,amount,currency,rate_unit,total_amount,terms) values('{job}','{run}','Fictional offer','Fictional company','online','published',1,'per_position',100,'EUR','fixed_total',100,'Fictional terms');
 insert into public.job_sessions(job_id,starts_at,ends_at) values('{job}',now()+interval '10 days',now()+interval '10 days 1 hour');",
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&teacher, &other], true).await?;

        let first = claim_job(&db, &teacher, &job, &key).await?;
        assert_eq!(first["status"], "confirmed");
        let first_claim_id = first["claim_id"]
            .as_str()
            .expect("first claim_id")
            .to_owned();

        assert_rejects(
            db.actor(
                &outsider,
                &format!("select public.decide_company_lecturer('{first_claim_id}','rejected')"),
            )
            .await,
            "Organisation access required",
        );

        db.actor(
            &company,
            &format!("select public.decide_company_lecturer('{first_claim_id}','rejected')"),
        )
        .await?;

        let receipt = claim_job(&db, &teacher, &job, &key).await?;
        assert_eq!(
            receipt,
            json!({ "status": "cancelled", "claim_id": first_claim_id })
        );
        assert_eq!(
            claim_job(&db, &teacher, &job, &random_uuid()).await?["status"],
            "not_eligible"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.assignment_replacement_eligibility('{job}','{teacher}',null)"
            ))
            .await?,
            "not_eligible"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.assignment_replacement_eligibility('{job}','{other}',null)"
            ))
            .await?,
            "eligible"
        );
        assert_rejects(
            db.actor(
                &teacher,
                &format!(
                    "select private.claim_job_before_company_rejection_guard('{job}','{}',1)",
                    random_uuid(),
                ),
            )
            .await,
            "permission denied",
        );
        assert_rejects(
            db.sql(&format!(
                "insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values('{job}','{teacher}','{}',100,'EUR','fixed_total',100,'Fictional terms',1)",
                random_uuid(),
            ))
            .await,
            "Lecturer is not eligible",
        );

        let second = claim_job(&db, &other, &job, &random_uuid()).await?;
        assert_eq!(second["status"], "confirmed");
        let second_claim_id = second["claim_id"]
            .as_str()
            .expect("second claim_id")
            .to_owned();

        assert_rejects(
            db.actor(
                &other,
                &format!(
                    "select public.propose_job_substitution('{second_claim_id}','{teacher}','Fictional transfer','{}')",
                    random_uuid(),
                ),
            )
            .await,
            "Target must be a qualified available lecturer",
        );

        let offer = db
            .actor(
                &other,
                &format!(
                    "select public.request_replacement('{second_claim_id}','Fictional replacement request','open',array[]::uuid[],false,'{}')",
                    random_uuid(),
                ),
            )
            .await?;
        assert_eq!(
            db.sql(&format!(
                "select private.replacement_eligible('{offer}','{teacher}')"
            ))
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.replacement_eligible('{offer}','{other}')"
            ))
            .await?,
            "f"
        );
        assert!(
            db.actor(
                &teacher,
                &format!(
                    "select public.claim_replacement('{offer}',1,1,'{}')",
                    random_uuid(),
                ),
            )
            .await?
            .contains("not_eligible")
        );

        let decide_sql = format!("select public.decide_company_lecturer('{second_claim_id}','rejected')");
        let concurrent_key = random_uuid();
        let (decide_res, claim_res) = tokio::join!(
            db.actor(&company, &decide_sql),
            claim_job(&db, &other, &job, &concurrent_key),
        );
        decide_res?;
        let concurrent_claim = claim_res?;
        let concurrent_status = concurrent_claim["status"].as_str().unwrap_or_default();
        assert!(
            matches!(
                concurrent_status,
                "already_assigned" | "filled" | "not_eligible"
            ),
            "unexpected concurrent claim status: {concurrent_status}"
        );
        assert_eq!(
            claim_job(&db, &other, &job, &random_uuid()).await?["status"],
            "not_eligible"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims where job_id='{job}' and status='confirmed'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            parse_rejections(
                &db.actor(
                    &company,
                    &format!("select public.company_rejected_lecturers('{job}')"),
                )
                .await?,
            )?
            .len(),
            2
        );
        assert_rejects(
            db.actor(
                &outsider,
                &format!("select public.company_rejected_lecturers('{job}')"),
            )
            .await,
            "Organisation access required",
        );
        assert_rejects(
            db.actor(
                &outsider,
                &format!("select public.release_company_rejection('{first_claim_id}')"),
            )
            .await,
            "Organisation access required",
        );

        db.actor(
            &company,
            &format!("select public.release_company_rejection('{first_claim_id}')"),
        )
        .await?;
        db.actor(
            &company,
            &format!("select public.release_company_rejection('{first_claim_id}')"),
        )
        .await?;

        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where action='company.lecturer_rejection_released' and resource_id='{first_claim_id}'"
            ))
            .await?,
            "1"
        );
        assert_eq!(
            parse_rejections(
                &db.actor(
                    &company,
                    &format!("select public.company_rejected_lecturers('{job}')"),
                )
                .await?,
            )?
            .len(),
            1
        );
        assert_eq!(claim_job(&db, &teacher, &job, &key).await?["status"], "cancelled");
        assert_eq!(
            claim_job(&db, &teacher, &job, &random_uuid()).await?["status"],
            "confirmed"
        );
        assert_eq!(
            claim_job(&db, &other, &job, &random_uuid()).await?["status"],
            "not_eligible"
        );

        println!(
            "PASS rejection guards claim, substitution eligibility, direct insert, receipt retry, cross-company access and concurrent claim"
        );
        Ok(())
    })
    .await
    .expect("db_company_rejection_reclaim failed");
}
