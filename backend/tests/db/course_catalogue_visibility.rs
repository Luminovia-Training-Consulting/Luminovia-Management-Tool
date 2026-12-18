//! Ported from `scripts/course-catalogue-visibility-db-tests.mjs`.
//! Compare course rows, workspaces and the marketplace before and after a real claim.

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

fn sorted_ids(ids: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = ids.iter().map(|s| (*s).to_owned()).collect();
    out.sort();
    out
}

async fn rpc(db: &TestDatabase, who: &str, operation: &str) -> Result<Value, QaError> {
    let raw = db
        .actor(who, &format!("select to_jsonb(public.{operation})"))
        .await?;
    if raw.is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(&raw)?)
    }
}

async fn raw_sorted(
    db: &TestDatabase,
    who: &str,
    table: &str,
    column: &str,
) -> Result<Vec<String>, QaError> {
    let val = db
        .actor_json(
            who,
            &format!(
                "select coalesce(jsonb_agg(distinct {column}),'[]'::jsonb) from public.{table}"
            ),
        )
        .await?;
    let arr = val
        .as_array()
        .ok_or_else(|| QaError::new("expected JSON array from raw query"))?;
    let mut out: Vec<String> = arr
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    out.sort();
    Ok(out)
}

async fn runs(db: &TestDatabase, who: &str) -> Result<Vec<String>, QaError> {
    raw_sorted(db, who, "course_runs", "id").await
}

async fn sessions(db: &TestDatabase, who: &str) -> Result<Vec<String>, QaError> {
    raw_sorted(db, who, "course_sessions", "course_run_id").await
}

async fn hub(db: &TestDatabase, who: &str) -> Result<Vec<String>, QaError> {
    let val = rpc(db, who, "my_course_workspaces()").await?;
    let arr = val
        .as_array()
        .ok_or_else(|| QaError::new("expected JSON array from my_course_workspaces"))?;
    let mut out: Vec<String> = arr
        .iter()
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .collect();
    out.sort();
    Ok(out)
}

async fn detail(db: &TestDatabase, who: &str, run: &str) -> Result<Value, QaError> {
    rpc(db, who, &format!("course_workspace({})", q(run))).await
}

async fn list_offers(db: &TestDatabase, who: &str) -> Result<Vec<String>, QaError> {
    let val = rpc(db, who, "job_offers()").await?;
    let arr = val
        .as_array()
        .ok_or_else(|| QaError::new("expected JSON array from job_offers"))?;
    Ok(arr
        .iter()
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .collect())
}

#[tokio::test]
async fn db_course_catalogue_visibility() {
    if !qa::require_portal_test_mode("db_course_catalogue_visibility") {
        return;
    }

    with_default_test_database("scoped_course_catalogue", |db| async move {
        let admin = random_uuid();
        let winner = random_uuid();
        let peer = random_uuid();
        let company_a = random_uuid();
        let company_b = random_uuid();
        let learner = random_uuid();
        let org_a = random_uuid();
        let org_b = random_uuid();
        let template = random_uuid();
        let assigned = random_uuid();
        let completed = random_uuid();
        let private_a = random_uuid();
        let private_b = random_uuid();
        let offer = random_uuid();
        let offer_session = random_uuid();

        let roles = [
            (&admin, "admin"),
            (&winner, "lecturer"),
            (&peer, "lecturer"),
            (&company_a, "client"),
            (&company_b, "client"),
            (&learner, "participant"),
        ];
        let run_ids = [&assigned, &completed, &private_a, &private_b];

        let users_sql = roles
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_sql = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let runs_sql = run_ids
            .iter()
            .map(|&id| {
                format!(
                    "({},{},{},{})",
                    q(id),
                    q(&template),
                    q(if id == &private_b { &org_b } else { &org_a }),
                    id == &private_a,
                )
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
              {users_sql};
             insert into public.user_roles(user_id,role) values
              {roles_sql};
             insert into public.organisations(id,name) values
              ({org_a},'Fictional company A'),({org_b},'Fictional company B');
             insert into public.client_organisation_memberships(user_id,organisation_id) values
              ({company_a},{org_a}),({company_b},{org_b});
             insert into public.course_templates(id,title) values({template},'Fictional training');
             insert into public.course_runs(id,template_id,organisation_id,published) values
              {runs_sql};
             insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
              values({offer_session},{assigned},'2061-04-10T08:00Z','2061-04-10T10:00Z'),
                    ({s2},{completed},'2026-01-10T08:00Z','2026-01-10T10:00Z'),
                    ({s3},{private_a},'2061-04-11T08:00Z','2061-04-11T10:00Z'),
                    ({s4},{private_b},'2061-04-12T08:00Z','2061-04-12T10:00Z');
             insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)
              values({offer},{assigned},'Fictional open course offer','Fictional company A','online','draft',100,'EUR','fixed_total',100,'Fictional accepted terms',false);
             insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
              values({offer},{offer_session},'2061-04-10T08:00Z','2061-04-10T10:00Z');",
            org_a = q(&org_a),
            org_b = q(&org_b),
            company_a = q(&company_a),
            company_b = q(&company_b),
            template = q(&template),
            offer_session = q(&offer_session),
            assigned = q(&assigned),
            completed = q(&completed),
            private_a = q(&private_a),
            private_b = q(&private_b),
            offer = q(&offer),
            s2 = q(&random_uuid()),
            s3 = q(&random_uuid()),
            s4 = q(&random_uuid()),
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&winner], true).await?;

        let set_offer_status = |status: &str| {
            let db = db.clone();
            let offer = offer.clone();
            let admin = admin.clone();
            let status = status.to_owned();
            async move {
                let version = db
                    .sql(&format!(
                        "select lifecycle_version from public.jobs where id={}",
                        q(&offer),
                    ))
                    .await?;
                rpc(
                    &db,
                    &admin,
                    &format!(
                        "manage_job_offer({},{},{version},{},'{{}}'::jsonb)",
                        q(&offer),
                        q(&status),
                        q(&random_uuid()),
                    ),
                )
                .await?;
                Ok::<(), QaError>(())
            }
        };

        let in_company_picker = || {
            let db = db.clone();
            let org_a = org_a.clone();
            let assigned = assigned.clone();
            async move {
                db.sql(&format!(
                    "select count(*) from private.company_participant_upcoming_courses({}, array[{}]::uuid[], now())",
                    q(&org_a),
                    q(&assigned),
                ))
                .await
            }
        };

        assert_eq!(
            runs(&db, &peer).await?,
            Vec::<String>::new(),
            "Neither an offer draft nor the legacy published flag grants a preview"
        );
        assert_eq!(in_company_picker().await?, "0");
        set_offer_status("published").await?;
        assert_eq!(in_company_picker().await?, "1");
        assert_eq!(list_offers(&db, &peer).await?, vec![offer.clone()]);
        assert_eq!(runs(&db, &peer).await?, Vec::<String>::new());
        set_offer_status("draft").await?;
        assert_eq!(in_company_picker().await?, "0");
        assert_eq!(list_offers(&db, &peer).await?, Vec::<String>::new());
        assert_eq!(runs(&db, &peer).await?, Vec::<String>::new());
        set_offer_status("published").await?;
        assert_eq!(runs(&db, &winner).await?, Vec::<String>::new());
        assert_eq!(runs(&db, &peer).await?, Vec::<String>::new());
        assert_eq!(hub(&db, &peer).await?, Vec::<String>::new());
        assert_eq!(list_offers(&db, &peer).await?, vec![offer.clone()]);
        assert_eq!(
            runs(&db, &company_a).await?,
            sorted_ids(&[&assigned, &completed, &private_a])
        );
        assert_eq!(sessions(&db, &company_b).await?, vec![private_b.clone()]);
        assert_rejects(detail(&db, &company_a, &private_b).await, "42501");
        assert_rejects(detail(&db, &company_b, &assigned).await, "42501");

        let quote = rpc(&db, &winner, &format!("job_detail({})", q(&offer))).await?;
        let terms_version = quote["terms_version"]
            .as_i64()
            .ok_or_else(|| QaError::new("job_detail missing terms_version"))?;
        let accepted = rpc(
            &db,
            &winner,
            &format!(
                "claim_job({},{},{terms_version})",
                q(&offer),
                q(&random_uuid()),
            ),
        )
        .await?;
        assert_eq!(accepted["status"], "confirmed");
        assert_eq!(runs(&db, &winner).await?, Vec::<String>::new());
        assert_eq!(sessions(&db, &winner).await?, vec![assigned.clone()]);
        assert_eq!(hub(&db, &winner).await?, vec![assigned.clone()]);
        rpc(
            &db,
            &admin,
            "save_assignment_customer_settings('on_confirmation',168,0)",
        )
        .await?;
        assert_eq!(runs(&db, &winner).await?, vec![assigned.clone()]);
        assert_eq!(sessions(&db, &winner).await?, vec![assigned.clone()]);
        assert_eq!(hub(&db, &winner).await?, vec![assigned.clone()]);
        assert_eq!(runs(&db, &peer).await?, Vec::<String>::new());
        assert_eq!(sessions(&db, &peer).await?, Vec::<String>::new());
        assert_eq!(hub(&db, &peer).await?, Vec::<String>::new());
        assert_eq!(list_offers(&db, &peer).await?, Vec::<String>::new());
        assert_rejects(
            rpc(&db, &peer, &format!("job_detail({})", q(&offer))).await,
            "42501",
        );
        assert_rejects(detail(&db, &peer, &assigned).await, "42501");

        // A cancelled old allocation cannot provide access to the fully assigned offer.
        db.sql(&format!(
            "insert into public.job_claims(job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version)
             values({},{},{},'cancelled',100,'EUR','fixed_total',100,'Fictional historical allocation',1);",
            q(&offer),
            q(&peer),
            q(&random_uuid()),
        ))
        .await?;
        assert_rejects(
            rpc(&db, &peer, &format!("job_detail({})", q(&offer))).await,
            "42501",
        );

        rpc(
            &db,
            &admin,
            &format!("set_company_premium({},true,0,{})", q(&org_a), q(&random_uuid())),
        )
        .await?;
        let learner_code = db
            .sql(&format!(
                "select luminovia_user_id from public.profiles where id={}",
                q(&learner),
            ))
            .await?;
        rpc(
            &db,
            &admin,
            &format!(
                "request_company_participant_link({},{},{})",
                q(&org_a),
                q(&learner_code),
                q(&random_uuid()),
            ),
        )
        .await?;
        rpc(
            &db,
            &learner,
            &format!(
                "accept_company_participant_invitation({},1,{})",
                q(&org_a),
                q(&random_uuid()),
            ),
        )
        .await?;
        rpc(
            &db,
            &admin,
            &format!("manage_course_enrolment({},{},'enrolled')", q(&assigned), q(&learner)),
        )
        .await?;
        rpc(
            &db,
            &admin,
            &format!("manage_course_enrolment({},{},'enrolled')", q(&completed), q(&learner)),
        )
        .await?;
        rpc(
            &db,
            &admin,
            &format!("manage_course_enrolment({},{},'completed')", q(&completed), q(&learner)),
        )
        .await?;
        assert_eq!(hub(&db, &learner).await?, sorted_ids(&[&assigned, &completed]));
        assert_eq!(
            detail(&db, &learner, &completed).await?["access"]["learner"],
            true
        );
        assert_rejects(detail(&db, &learner, &private_a).await, "42501");
        assert_rejects(detail(&db, &learner, &private_b).await, "42501");
        assert_eq!(hub(&db, &company_b).await?, vec![private_b.clone()]);

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            q(&company_a),
        ))
        .await?;
        assert_eq!(runs(&db, &company_a).await?, Vec::<String>::new());
        assert_eq!(hub(&db, &company_a).await?, Vec::<String>::new());
        println!(
            "PASS Draft, live, withdrawn, claimed-course, cross-company and individually enrolled past/upcoming course visibility."
        );
        Ok(())
    })
    .await
    .expect("db_course_catalogue_visibility failed");
}
