//! Ported from `scripts/lecturer-role-boundaries-db-tests.mjs`.
//! Verify isolated role grants against actual PostgreSQL claims and invoice routes.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

fn assert_err_matches(res: Result<impl std::fmt::Debug, QaError>, code: &str, context: &str) {
    let err = res.expect_err(&format!("expected {code} ({context})"));
    assert!(err.matches(code), "expected {code} ({context}), got: {err}");
}

fn invoice_call(key: &str, owner: Option<&str>, mime: &str) -> String {
    let owner_sql = match owner {
        Some(id) => q(id),
        None => "null".to_owned(),
    };
    format!(
        "public.reserve_document('Fictional invoice.pdf',{},128,'personal','invoice',null,null,{},null,{owner_sql})",
        q(mime),
        q(key),
    )
}

async fn claim_job(db: &TestDatabase, who: &str, offer: &str) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "select public.claim_job({},{},1)",
            q(offer),
            q(&random_uuid())
        ),
    )
    .await
}

async fn reserve_invoice(
    db: &TestDatabase,
    who: &str,
    key: &str,
    owner: Option<&str>,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!("select {}", invoice_call(key, owner, "application/pdf")),
    )
    .await
}

async fn eligibility(db: &TestDatabase, who: &str) -> Result<Value, QaError> {
    db.actor_json(who, "select public.commercial_access()")
        .await
}

async fn service(db: &TestDatabase, body: &str) -> Result<String, QaError> {
    db.sql(&format!("begin;set local role service_role;{body};commit;"))
        .await
}

#[tokio::test]
async fn db_lecturer_role_boundaries() {
    if !qa::require_portal_test_mode("db_lecturer_role_boundaries") {
        return;
    }

    with_default_test_database("lecturer_role_boundary", |db| async move {
        let role_names = [
            "admin",
            "management",
            "client",
            "participant",
            "lecturer",
            "senior_lecturer",
            "client_lecturer",
            "manager_lecturer",
        ];
        let accounts: BTreeMap<&str, String> = role_names
            .iter()
            .map(|&name| (name, random_uuid()))
            .collect();

        let grants: [(&str, &[&str]); 8] = [
            ("admin", &["admin"]),
            ("management", &["management"]),
            ("client", &["client"]),
            ("participant", &["participant"]),
            ("lecturer", &["lecturer"]),
            ("senior_lecturer", &["senior_lecturer"]),
            ("client_lecturer", &["client", "lecturer"]),
            ("manager_lecturer", &["management", "lecturer"]),
        ];

        let user_values = accounts
            .iter()
            .map(|(name, id)| format!("({},{},now())", q(id), q(&format!("{name}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = grants
            .iter()
            .flat_map(|(name, roles)| {
                let id = &accounts[name];
                roles.iter().map(move |role| format!("({},{})", q(id), q(role)))
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values {user_values};\n        insert into public.user_roles(user_id,role) values {role_values};"
        ))
        .await?;

        let lecturer_roles = [
            "lecturer",
            "senior_lecturer",
            "client_lecturer",
            "manager_lecturer",
        ];
        let lecturer_ids: Vec<&str> = lecturer_roles
            .iter()
            .map(|r| accounts[r].as_str())
            .collect();
        takeover_lecturer_fixtures(&db, &lecturer_ids, true).await?;

        let assigned_course = random_uuid();
        let template = random_uuid();
        let course_company = random_uuid();
        let company_lecturer = &accounts["client_lecturer"];
        db.sql(&format!(
            "insert into public.organisations(id,name) values ({},'Fictional course company');\n          insert into public.course_templates(id,title) values ({},'Assigned instruction');\n          insert into public.course_runs(id,template_id,organisation_id,delivery_type,time_zone)\n          values ({},{},{},'online','UTC');",
            q(&course_company),
            q(&template),
            q(&assigned_course),
            q(&template),
            q(&course_company),
        ))
        .await?;

        // Each permitted claimer needs a separate single-position offer so role
        // eligibility is tested independently of another actor's reservation.
        let offer_roles = [
            "admin",
            "lecturer",
            "senior_lecturer",
            "client_lecturer",
            "manager_lecturer",
        ];
        let offers: BTreeMap<&str, String> = offer_roles
            .iter()
            .map(|&r| (r, random_uuid()))
            .collect();
        let job_values = offers
            .iter()
            .map(|(role, offer)| {
                let course_run_sql = if *role == "client_lecturer" {
                    q(&assigned_course)
                } else {
                    "null".to_owned()
                };
                format!(
                    "({},'Fictional instruction','Fictional company','online','published',200,200,'EUR','fixed_total','Fictional terms',1,'per_position',false,{course_run_sql})",
                    q(offer),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let session_values = offers
            .values()
            .map(|offer| {
                format!(
                    "({},now()+interval '2 days',now()+interval '2 days 1 hour')",
                    q(offer)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,capacity,capacity_basis,requires_contract,course_run_id)\n        values {job_values};\n        insert into public.job_sessions(job_id, starts_at, ends_at)\n        values {session_values};"
        ))
        .await?;

        for role in ["admin", "management", "client", "participant"] {
            let who = &accounts[role];
            if role == "participant" {
                assert_err_matches(
                    claim_job(&db, who, &offers["admin"]).await,
                    "42501",
                    role,
                );
            } else {
                // Internal administrators may accept their own offer without
                // acquiring the separate permission to submit a lecturer invoice.
                let expected_status = if role == "admin" {
                    "confirmed"
                } else {
                    "not_eligible"
                };
                assert_eq!(
                    claim_job(&db, who, &offers["admin"]).await?["status"],
                    expected_status,
                    "{role}"
                );
                assert_eq!(
                    eligibility(&db, who).await?["can_submit_invoice"],
                    false,
                    "{role}"
                );
            }
            assert_err_matches(
                reserve_invoice(&db, who, &random_uuid(), None).await,
                "42501",
                role,
            );
        }

        assert_eq!(
            db.sql(&format!(
                "select coalesce(string_agg(lecturer_id::text, ','), '')\n             from public.job_claims where job_id = {} and status = 'confirmed'",
                q(&offers["admin"]),
            ))
            .await?,
            accounts["admin"]
        );
        assert_eq!(
            db.sql("select count(*) from public.documents where kind = 'invoice'")
                .await?,
            "0"
        );
        for role in ["admin", "management"] {
            assert_eq!(
                eligibility(&db, &accounts[role]).await?["can_manage_finance"],
                true,
                "{role}"
            );
        }

        assert_err_matches(
            db.actor(
                &accounts["client"],
                &format!(
                    "select {}",
                    invoice_call(&random_uuid(), Some(&accounts["lecturer"]), "application/pdf")
                ),
            )
            .await,
            "42501",
            "client on behalf of lecturer",
        );
        assert_err_matches(
            db.actor(
                &accounts["management"],
                &format!(
                    "select {}",
                    invoice_call(&random_uuid(), Some(&accounts["participant"]), "application/pdf")
                ),
            )
            .await,
            "42501",
            "management on behalf of participant",
        );

        let on_behalf = reserve_invoice(
            &db,
            &accounts["management"],
            &random_uuid(),
            Some(&accounts["lecturer"]),
        )
        .await?;
        let on_behalf_doc = on_behalf["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing document_id"))?;
        let on_behalf_ver = on_behalf["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing version_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select owner_id from public.documents where id = {}",
                q(on_behalf_doc),
            ))
            .await?,
            accounts["lecturer"]
        );
        assert_eq!(
            db.sql(&format!(
                "select uploaded_by from public.document_versions where id = {}",
                q(on_behalf_ver),
            ))
            .await?,
            accounts["management"]
        );

        for role in lecturer_roles {
            let who = &accounts[role];
            assert_eq!(
                claim_job(&db, who, &offers[role]).await?["status"],
                "confirmed",
                "{role}"
            );
            assert_eq!(
                eligibility(&db, who).await?["can_submit_invoice"],
                true,
                "{role}"
            );
            assert_eq!(
                reserve_invoice(&db, who, &random_uuid(), None).await?["status"],
                "quarantined",
                "{role}"
            );
        }

        assert_err_matches(
            db.actor(
                &accounts["lecturer"],
                &format!("select {}", invoice_call(&random_uuid(), None, "text/plain")),
            )
            .await,
            "22023",
            "text/plain invoice",
        );
        println!(
            "PASS lecturer grants permit claims and invoice PDFs; administrators can claim without invoicing; company and management roles still cannot claim"
        );

        assert_eq!(
            db.actor_json(company_lecturer, "select public.my_course_workspaces()")
                .await?[0]["id"],
            assigned_course
        );
        db.sql(&format!(
            "delete from public.user_roles where user_id = {} and role = 'lecturer'",
            q(company_lecturer),
        ))
        .await?;
        assert_eq!(
            db.actor_json(company_lecturer, "select public.my_course_workspaces()")
                .await?,
            serde_json::json!([])
        );
        assert_err_matches(
            db.actor(
                company_lecturer,
                &format!("select public.course_workspace({})", q(&assigned_course)),
            )
            .await,
            "42501",
            "revoked companyLecturer course_workspace",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims where job_id = {} and lecturer_id = {} and status = 'confirmed'",
                q(&offers["client_lecturer"]),
                q(company_lecturer),
            ))
            .await?,
            "1"
        );
        println!(
            "PASS revoking teaching access hides a retained assignment from an unrelated company role"
        );

        let who = &accounts["manager_lecturer"];
        let idempotency = random_uuid();
        let reserved = reserve_invoice(&db, who, &idempotency, None).await?;
        let document = reserved["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing document_id"))?
            .to_owned();
        let version = reserved["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing version_id"))?
            .to_owned();

        let upload_authority = |actor_id: &str| {
            let db = db.clone();
            let actor_id = actor_id.to_owned();
            let document = document.clone();
            let version = version.clone();
            async move {
                db.actor(
                    &actor_id,
                    &format!(
                        "select public.can_finalize_invoice_upload({},{})",
                        q(&document),
                        q(&version),
                    ),
                )
                .await
            }
        };
        assert_eq!(upload_authority(who).await?, "t");
        assert_eq!(upload_authority(&accounts["management"]).await?, "f");
        assert_eq!(upload_authority(&accounts["lecturer"]).await?, "f");

        let lease = service(
            &db,
            &format!(
                "select public.deletion_upload_begin({},{});\n        update public.document_versions set status='scanning' where id={};\n        update public.documents set status='scanning' where id={}",
                q(&document),
                q(&version),
                q(&version),
                q(&document),
            ),
        )
        .await?;

        let complete_call = |token: &str| {
            format!(
                "public.complete_invoice_upload({},{},{},{},'Fictional scanner')",
                q(&document),
                q(&version),
                q(token),
                q(&"a".repeat(64)),
            )
        };
        assert_err_matches(
            db.actor(who, &format!("select {}", complete_call(&lease))).await,
            "42501",
            "actor complete_invoice_upload",
        );
        assert_err_matches(
            service(&db, &format!("select {}", complete_call(&random_uuid()))).await,
            "42501",
            "service complete_invoice_upload with wrong token",
        );

        // Leaving management assigned keeps the same authenticated actor active.
        db.sql(&format!(
            "delete from public.user_roles where user_id = {} and role = 'lecturer'",
            q(who),
        ))
        .await?;
        assert_eq!(upload_authority(who).await?, "f");
        assert_err_matches(
            reserve_invoice(&db, who, &idempotency, None).await,
            "42501",
            "retry after lecturer role removed",
        );
        assert_err_matches(
            service(&db, &format!("select {}", complete_call(&lease))).await,
            "42501",
            "complete_invoice_upload after lecturer role removed",
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.document_versions where id = {}",
                q(&version),
            ))
            .await?,
            "scanning"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where action = 'document.scan_clean' and resource_id = {}",
                q(&document),
            ))
            .await?,
            "0"
        );

        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'lecturer')",
            q(who),
        ))
        .await?;
        service(
            &db,
            &format!(
                "select {};select public.deletion_upload_end({})",
                complete_call(&lease),
                q(&lease),
            ),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select status from public.documents where id = {}",
                q(&document),
            ))
            .await?,
            "clean"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where action = 'document.scan_clean' and resource_id = {}",
                q(&document),
            ))
            .await?,
            "1"
        );
        println!(
            "PASS current roles protect exact reservation retries and scanning completion, with no false clean state or audit after revocation"
        );

        let past_job = random_uuid();
        let past_claim = random_uuid();
        db.sql(&format!(
            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,requires_contract)\n        values ({},'Completed instruction','Fictional company','online','filled',200,200,'EUR','fixed_total','Fictional terms',false);\n        insert into public.job_sessions(job_id,starts_at,ends_at) values ({},now()-interval '2 days',now()-interval '2 days'+interval '1 hour');\n        insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version)\n        values ({},{},{},{},'confirmed',200,200,'EUR','fixed_total','Fictional terms',1);\n        insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n        select {},{},starts_at,ends_at from public.job_sessions where job_id={}",
            q(&past_job),
            q(&past_job),
            q(&past_claim),
            q(&past_job),
            q(who),
            q(&random_uuid()),
            q(&past_claim),
            q(who),
            q(&past_job),
        ))
        .await?;

        let receipt = random_uuid();
        let submit = |user: &str| {
            let db = db.clone();
            let user = user.to_owned();
            let past_claim = past_claim.clone();
            let version = version.clone();
            let receipt = receipt.clone();
            async move {
                db.actor(
                    &user,
                    &format!(
                        "select public.submit_invoice('FICTIONAL-1',array[{}::uuid],{},current_date,null,{})",
                        q(&past_claim),
                        q(&version),
                        q(&receipt),
                    ),
                )
                .await
            }
        };

        assert_err_matches(submit(&accounts["client"]).await, "42501", "client submit");
        assert_err_matches(
            submit(&accounts["management"]).await,
            "42501",
            "management submit",
        );
        assert_err_matches(submit(&accounts["lecturer"]).await, "42501", "lecturer submit");

        let invoice = submit(who).await?;
        assert_eq!(submit(who).await?, invoice);

        db.sql(&format!(
            "delete from public.user_roles where user_id = {} and role = 'lecturer'",
            q(who),
        ))
        .await?;
        assert_err_matches(submit(who).await, "42501", "revoked submit");
        assert_eq!(
            db.actor(
                who,
                &format!(
                    "select count(*) from public.invoices where id = {} and user_id = {}",
                    q(&invoice),
                    q(who),
                ),
            )
            .await?,
            "1"
        );
        assert_eq!(
            db.actor(
                &accounts["management"],
                &format!("select count(*) from public.invoices where id = {}", q(&invoice)),
            )
            .await?,
            "1"
        );
        assert_eq!(
            db.actor(
                &accounts["client"],
                &format!("select count(*) from public.invoices where id = {}", q(&invoice)),
            )
            .await?,
            "0"
        );
        println!(
            "PASS own invoice submission and exact retry obey the teaching role; history, staff review and company isolation stay intact"
        );
        Ok(())
    })
    .await
    .expect("db_lecturer_role_boundaries failed");
}
