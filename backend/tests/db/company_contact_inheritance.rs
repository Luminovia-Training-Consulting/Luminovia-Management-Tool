//! Ported from `scripts/company-contact-inheritance-db-tests.mjs`.
//! Exercise company course contact precedence through the normal scoped RPCs.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select to_jsonb(public.{name}({args}))"))
        .await
}

async fn directory(db: &TestDatabase, who: &str, company: &str) -> Result<Value, QaError> {
    rpc(db, who, "company_class_directory", &q(company)).await
}

async fn workspace(db: &TestDatabase, who: &str, course: &str) -> Result<Value, QaError> {
    rpc(db, who, "course_workspace", &q(course)).await
}

async fn briefing(db: &TestDatabase, who: &str, job: &str) -> Result<Value, QaError> {
    rpc(db, who, "job_briefing", &q(job)).await
}

async fn select_course_contact(
    db: &TestDatabase,
    manager: &str,
    run: &str,
    contact_id: Option<&str>,
) -> Result<Value, QaError> {
    let ws = workspace(db, manager, run).await?;
    let settings_version = ws["settings_version"]
        .as_i64()
        .ok_or_else(|| QaError::new("workspace.settings_version must be i64"))?;
    let payload_str = serde_json::to_string(&json!({ "contact_id": contact_id }))?;
    rpc(
        db,
        manager,
        "course_workspace_action",
        &format!(
            "{},'contact_select',{}::jsonb,{settings_version}",
            q(run),
            q(&payload_str)
        ),
    )
    .await
}

#[tokio::test]
async fn db_company_contact_inheritance() {
    if !qa::require_portal_test_mode("db_company_contact_inheritance") {
        return;
    }

    with_default_test_database("company_contact", |db| async move {
        db.apply_password_only_permission_policy().await?;

        let manager = random_uuid();
        let lecturer = random_uuid();
        let client = random_uuid();
        let foreign_client = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let primary = random_uuid();
        let latest = random_uuid();
        let alternate = random_uuid();
        let foreign = random_uuid();
        let existing_run = random_uuid();
        let template = random_uuid();

        db.sql(&format!(
            "\n    insert into auth.users(id,email) values\n      ({},'manager@example.invalid'),({},'lecturer@example.invalid'),\n      ({},'client@example.invalid'),({},'foreign@example.invalid');\n    insert into public.user_roles(user_id,role) values\n      ({},'management'),({},'lecturer'),\n      ({},'client'),({},'client');\n    insert into public.organisations(id,name) values\n      ({},'Fictional company'),({},'Other fictional company');\n    insert into public.client_organisation_memberships(user_id,organisation_id) values\n      ({},{}),({},{});\n    insert into public.organisation_contacts(id,organisation_id,name,email,phone,created_at,notes) values\n      ({}, {},'Configured contact','default@example.invalid','','2020-01-01','Private company note'),\n      ({}, {},'Course contact','','+49 40 123','2020-01-02','Private course note'),\n      ({}, {},'Newest contact','invalid','++123','2020-01-03',''),\n      ({}, {},'Other company contact','other@example.invalid','','2020-01-04','');\n    insert into public.course_templates(id,title) values ({},'Existing fictional course');\n    insert into public.course_runs(id,template_id,organisation_id,created_at)\n      values ({},{},{},'2020-01-01');\n  ",
            q(&manager),
            q(&lecturer),
            q(&client),
            q(&foreign_client),
            q(&manager),
            q(&lecturer),
            q(&client),
            q(&foreign_client),
            q(&company),
            q(&other_company),
            q(&client),
            q(&company),
            q(&foreign_client),
            q(&other_company),
            q(&primary),
            q(&company),
            q(&alternate),
            q(&company),
            q(&latest),
            q(&company),
            q(&foreign),
            q(&other_company),
            q(&template),
            q(&existing_run),
            q(&template),
            q(&company),
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;

        let start = now_ms() + 5 * 86_400_000;
        let starts_at = format_utc_millis(start)?;
        let ends_at = format_utc_millis(start + 7_200_000)?;
        let job_payload = serde_json::to_string(&json!({
            "title": "Fictional assignment",
            "customer_name": "Fictional company",
            "delivery_type": "online",
            "status": "published",
            "currency": "EUR",
            "rate_unit": "fixed_total",
            "amount": 150,
            "total_amount": 150,
            "terms": "Agreed fictional terms",
            "requires_contract": false,
            "sessions": [
                {
                    "starts_at": starts_at,
                    "ends_at": ends_at,
                },
            ],
        }))?;
        let job_val = rpc(
            &db,
            &manager,
            "create_capacity_job",
            &format!(
                "{}::jsonb,1,{},{}",
                q(&job_payload),
                q(&random_uuid()),
                q(&company)
            ),
        )
        .await?;
        let job = job_val
            .as_str()
            .ok_or_else(|| QaError::new("create_capacity_job must return uuid string"))?
            .to_owned();
        let run = db
            .sql(&format!(
                "select course_run_id from public.jobs where id = {}",
                q(&job)
            ))
            .await?;

        assert_eq!(
            briefing(&db, &manager, &job).await?["fallback_contact"],
            Value::Null
        );
        assert_eq!(
            directory(&db, &manager, &company).await?["contact_id"],
            Value::Null
        );
        assert_eq!(
            directory(&db, &manager, &company).await?["contact_source"],
            Value::Null
        );
        assert_eq!(workspace(&db, &manager, &run).await?["contact"], Value::Null);
        assert_eq!(
            workspace(&db, &manager, &run).await?["contact_source"],
            Value::Null
        );
        // Dispatch and transactional mail retain their established separate fallback.
        assert_eq!(
            db.sql(&format!(
                "select private.dispatch_contact({})->>'name'",
                q(&company)
            ))
            .await?,
            "Newest contact"
        );

        for denied in [
            rpc(
                &db,
                &manager,
                "save_company_dispatch_settings",
                &format!("{},{}", q(&company), q(&foreign)),
            )
            .await,
            directory(&db, &foreign_client, &company).await,
            workspace(&db, &foreign_client, &run).await,
            rpc(
                &db,
                &foreign_client,
                "save_company_dispatch_settings",
                &format!("{},{}", q(&company), q(&primary)),
            )
            .await,
        ] {
            let err = denied.expect_err("expected 42501 denial");
            assert!(err.matches("42501"), "{err}");
        }

        db.sql(&format!(
            "update public.organisation_contacts set archived_at = now() where id = {}",
            q(&alternate)
        ))
        .await?;
        assert_eq!(
            directory(&db, &manager, &company).await?["contact_source"],
            "company_single"
        );
        assert_eq!(
            directory(&db, &manager, &company).await?["contact_id"],
            primary
        );
        for course in [&existing_run, &run] {
            let state = workspace(&db, &manager, course).await?;
            assert_eq!(state["contact_source"], "company_single");
            assert!(state["selected_contact_id"].is_null());
            assert_eq!(
                state["contact"],
                json!({
                    "name": "Configured contact",
                    "email": "default@example.invalid",
                    "phone": "",
                })
            );
        }
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_workspace_settings\n    where run_id in ({}, {}) and contact_id is not null",
                q(&existing_run),
                q(&run),
            ))
            .await?,
            "0"
        );
        assert_eq!(
            briefing(&db, &manager, &job).await?["fallback_contact"]["name"],
            "Configured contact"
        );
        db.sql(&format!(
            "update public.organisation_contacts set archived_at = null where id = {}",
            q(&alternate)
        ))
        .await?;

        let configured = rpc(
            &db,
            &client,
            "save_company_dispatch_settings",
            &format!("{},{}", q(&company), q(&primary)),
        )
        .await?;
        assert_eq!(configured["contact_id"], primary);
        assert_eq!(configured["contact_source"], "company_default");
        assert_eq!(
            workspace(&db, &client, &run).await?["contact_source"],
            "company_default"
        );
        assert_eq!(
            briefing(&db, &manager, &job).await?["fallback_contact"]["name"],
            "Configured contact"
        );
        assert_eq!(
            briefing(&db, &lecturer, &job).await?["fallback_contact"],
            Value::Null
        );

        let claim = rpc(
            &db,
            &lecturer,
            "claim_job",
            &format!("{},{},1", q(&job), q(&random_uuid())),
        )
        .await?;
        assert_eq!(claim["status"], "confirmed");
        assert_eq!(
            briefing(&db, &lecturer, &job).await?["fallback_contact"]["name"],
            "Configured contact"
        );
        assert_eq!(
            workspace(&db, &lecturer, &run).await?["contact_source"],
            "company_default"
        );

        db.sql(&format!(
            "insert into private.company_premium_settings(organisation_id,enabled) values ({},true)",
            q(&company)
        ))
        .await?;
        assert_eq!(
            workspace(&db, &manager, &run).await?["contact_source"],
            "company_default"
        );
        let foreign_err = select_course_contact(&db, &manager, &run, Some(&foreign))
            .await
            .expect_err("expected 42501 for foreign contact selection");
        assert!(foreign_err.matches("42501"), "{foreign_err}");
        select_course_contact(&db, &manager, &run, Some(&alternate)).await?;
        assert_eq!(
            workspace(&db, &manager, &run).await?["contact_source"],
            "course"
        );
        assert_eq!(
            workspace(&db, &manager, &run).await?["selected_contact_id"],
            alternate
        );
        assert_eq!(
            briefing(&db, &lecturer, &job).await?["fallback_contact"]["name"],
            "Course contact"
        );
        assert_eq!(
            workspace(&db, &manager, &existing_run).await?["contact_source"],
            "company_default"
        );
        select_course_contact(&db, &manager, &run, None).await?;
        assert_eq!(
            workspace(&db, &manager, &run).await?["contact_source"],
            "company_default"
        );
        assert_eq!(
            workspace(&db, &manager, &run).await?["selected_contact_id"],
            Value::Null
        );
        select_course_contact(&db, &manager, &run, Some(&alternate)).await?;

        db.sql(&format!(
            "update public.organisation_contacts set archived_at = now() where id = {}",
            q(&alternate)
        ))
        .await?;
        assert_eq!(
            briefing(&db, &lecturer, &job).await?["fallback_contact"]["name"],
            "Configured contact"
        );
        assert_eq!(
            workspace(&db, &manager, &run).await?["contact_source"],
            "company_default"
        );
        db.sql(&format!(
            "update private.course_workspace_settings set contact_id = {} where run_id = {}",
            q(&foreign),
            q(&run)
        ))
        .await?;
        assert_eq!(
            workspace(&db, &manager, &run).await?["contact_source"],
            "company_default"
        );
        assert_eq!(
            workspace(&db, &manager, &run).await?["contact"]["name"],
            "Configured contact"
        );

        let cleared = rpc(
            &db,
            &manager,
            "save_company_dispatch_settings",
            &format!("{},null", q(&company)),
        )
        .await?;
        assert_eq!(cleared["contact_source"], "none");
        assert_eq!(cleared["contact_id"], Value::Null);
        assert_eq!(
            workspace(&db, &manager, &run).await?["contact_source"],
            Value::Null
        );
        assert_eq!(
            workspace(&db, &manager, &existing_run).await?["contact"],
            Value::Null
        );
        assert_eq!(
            briefing(&db, &lecturer, &job).await?["fallback_contact"],
            Value::Null
        );

        println!(
            "PASS company contact ambiguity, live default inheritance, role scopes and explicit course precedence"
        );
        Ok(())
    })
    .await
    .expect("db_company_contact_inheritance failed");
}
