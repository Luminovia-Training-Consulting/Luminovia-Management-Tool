//! Ported from `scripts/course-takeover-db-tests.mjs`.
//! Exercise native claims and staff confirmation with fictional agreements and schedules.

use serde_json::Value;

use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::takeover::{takeover_company_fixture, takeover_lecturer_fixtures};
use crate::qa::util::random_uuid;

#[tokio::test]
async fn db_course_takeover() {
    if !crate::qa::require_portal_test_mode("db_course_takeover") {
        return;
    }

    with_default_test_database("course_takeover", |db| async move {
        let lecturer = random_uuid();
        let company_lecturer = random_uuid();
        let manager = random_uuid();
        let company = random_uuid();
        let unrelated = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let company_manual_run = random_uuid();
        let direct = random_uuid();
        let manual_job = random_uuid();
        let company_job = random_uuid();
        let company_manual_job = random_uuid();
        let subject = random_uuid();
        let second_subject = random_uuid();
        let contract = random_uuid();
        let admin_job = random_uuid();
        let overlap_job = random_uuid();

        let users_sql = [&lecturer, &company_lecturer, &manager]
            .iter()
            .map(|id| format!("({}, {}, now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at) values\n      {users_sql};\n    insert into public.user_roles(user_id,role) values\n      ({lecturer_q},'lecturer'),({company_lecturer_q},'lecturer'),({manager_q},'admin');\n    insert into public.organisations(id,name) values\n      ({company_q},'Fictional teaching company'),({unrelated_q},'Fictional unrelated company');\n    insert into private.company_lecturers(organisation_id,lecturer_id) values\n      ({company_q},{company_lecturer_q}),({unrelated_q},{company_lecturer_q});\n    insert into public.topics(id,label_de,label_en,kind) values\n      ({subject_q},'Fiktives Thema 1','Fictional topic 1','topic'),({second_subject_q},'Fiktives Thema 2','Fictional topic 2','topic');\n    insert into public.course_templates(id,title) values ({template_q},'Fictional course');\n    insert into public.course_template_topics(template_id,topic_id) values ({template_q},{second_subject_q});\n    insert into public.course_runs(id,template_id,organisation_id,own_lecturers_only,teaching_language)\n      values ({run_q},{template_q},{company_q},true,'en'),\n        ({company_manual_run_q},{template_q},{company_q},true,'en');\n    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract,company_internal)\n    values\n      ({direct_q},null,'Direct example','Fictional','online','published',100,'EUR','fixed_total',100,'Terms',false,false),\n      ({manual_job_q},null,'Manual example','Fictional','online','published',100,'EUR','fixed_total',100,'Terms',true,false),\n      ({company_job_q},{run_q},'Company example','Fictional','online','published',0,'EUR','fixed_total',0,'Terms',false,true),\n      ({company_manual_job_q},{company_manual_run_q},'Company manual example','Fictional','online','published',0,'EUR','fixed_total',0,'Terms',false,true);\n    insert into public.job_requirements(job_id,topic_id) values\n      ({direct_q},{second_subject_q}),({manual_job_q},{second_subject_q}),\n      ({company_job_q},{subject_q}),({company_manual_job_q},{subject_q});\n    insert into public.job_sessions(job_id,starts_at,ends_at) values\n      ({direct_q},'2040-01-10 09:00Z','2040-01-10 10:00Z'),\n      ({company_job_q},'2040-01-11 09:00Z','2040-01-11 10:00Z'),\n      ({manual_job_q},'2040-01-12 09:00Z','2040-01-12 10:00Z'),\n      ({manual_job_q},'2040-01-13 09:00Z','2040-01-13 10:00Z'),\n      ({company_manual_job_q},'2040-01-14 09:00Z','2040-01-14 10:00Z');\n    insert into public.lecturer_topics(user_id,topic_id) values\n      ({lecturer_q},{subject_q}),({company_lecturer_q},{subject_q});\n  ",
            lecturer_q = q(&lecturer),
            company_lecturer_q = q(&company_lecturer),
            manager_q = q(&manager),
            company_q = q(&company),
            unrelated_q = q(&unrelated),
            subject_q = q(&subject),
            second_subject_q = q(&second_subject),
            template_q = q(&template),
            run_q = q(&run),
            company_manual_run_q = q(&company_manual_run),
            direct_q = q(&direct),
            manual_job_q = q(&manual_job),
            company_job_q = q(&company_job),
            company_manual_job_q = q(&company_manual_job),
        ))
        .await?;

        let claim = |who: &str, job: &str, request: Option<&str>, version: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let req_id = request.map(str::to_owned).unwrap_or_else(random_uuid);
            let sql_stmt = format!("select public.claim_job({},{},{version})", q(job), q(&req_id));
            async move { db.actor_json(&who, &sql_stmt).await }
        };
        let assign = |who: &str, job: &str| {
            let db = db.clone();
            let mgr = manager.clone();
            let sql_stmt = format!(
                "select public.manual_assign_job({},{},1,1,{})",
                q(job),
                q(who),
                q(&random_uuid())
            );
            async move { db.actor_json(&mgr, &sql_stmt).await }
        };
        let assign_with_exception = |who: &str, job: &str, request: Option<&str>| {
            let db = db.clone();
            let mgr = manager.clone();
            let req_id = request.map(str::to_owned).unwrap_or_else(random_uuid);
            let sql_stmt = format!(
                "select public.manual_assign_job_with_exception({},{},1,1,{})",
                q(job),
                q(who),
                q(&req_id)
            );
            async move { db.actor_json(&mgr, &sql_stmt).await }
        };
        let candidate_list = |job: &str| {
            let db = db.clone();
            let mgr = manager.clone();
            let sql_stmt = format!("select public.manual_assignment_candidates({})", q(job));
            async move { db.actor_json(&mgr, &sql_stmt).await }
        };
        let find_eligibility = |candidates: &Value, id: &str| -> Option<String> {
            candidates
                .as_array()
                .and_then(|arr| arr.iter().find(|item| item["id"].as_str() == Some(id)))
                .and_then(|item| item["eligibility"].as_str())
                .map(str::to_owned)
        };

        // Offers remain visible without the listed expertise. The contract still
        // has to cover the work before either actor can confirm an allocation.
        let detail = db
            .actor_json(&lecturer, &format!("select public.job_detail({})", q(&direct)))
            .await?;
        assert_eq!(detail["id"], direct);
        let marketplace = db
            .actor_json(&lecturer, "select public.job_discovery()")
            .await?;
        assert!(
            marketplace["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["id"] == direct))
        );
        assert_eq!(
            claim(&lecturer, &direct, None, 1).await?["status"],
            "prerequisite_missing"
        );
        assert_eq!(
            assign(&lecturer, &manual_job).await?["status"],
            "prerequisite_missing"
        );
        db.sql(&format!(
            "insert into public.contracts(user_id,status,effective_from,expires_at,version)\n    values ({},'active','2039-01-01Z','2040-01-09Z',1)",
            q(&lecturer)
        ))
        .await?;
        assert_eq!(
            claim(&lecturer, &direct, None, 1).await?["status"],
            "prerequisite_missing"
        );
        assert_eq!(
            assign(&lecturer, &manual_job).await?["status"],
            "prerequisite_missing"
        );
        assert_eq!(db.sql("select count(*) from public.job_claims").await?, "0");
        assert_eq!(
            db.sql("select count(*) from public.assignment_sessions")
                .await?,
            "0"
        );

        db.sql(&format!(
            "insert into public.contracts(id,user_id,status,effective_from,expires_at,version)\n    values ({},{},'active','2040-01-09Z','2040-02-01Z',2)",
            q(&contract),
            q(&lecturer)
        ))
        .await?;
        assert_eq!(
            claim(&lecturer, &direct, None, 1).await?["status"],
            "prerequisite_missing"
        );
        takeover_lecturer_fixtures(&db, &[&lecturer], false).await?;
        let request = random_uuid();
        let accepted = claim(&lecturer, &direct, Some(&request), 1).await?;
        assert_eq!(accepted["status"], "confirmed");
        let accepted_claim_id = accepted["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing accepted claim_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select contract_id from public.job_claims where id={}",
                q(accepted_claim_id)
            ))
            .await?,
            contract
        );
        assert_eq!(
            claim(&lecturer, &direct, Some(&request), 1).await?,
            accepted
        );

        // A conflict on the last session blocks the entire staff allocation.
        db.sql(&format!(
            "insert into public.personal_events(user_id,title,starts_at,ends_at)\n    values ({},'Fictional conflict','2040-01-13 09:30Z','2040-01-13 10:30Z')",
            q(&lecturer)
        ))
        .await?;
        assert_eq!(assign(&lecturer, &manual_job).await?["status"], "conflict");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims where job_id={}",
                q(&manual_job)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql("select count(*) from public.assignment_sessions")
                .await?,
            "1"
        );
        db.sql(&format!(
            "delete from public.personal_events where user_id={}",
            q(&lecturer)
        ))
        .await?;
        assert_eq!(
            find_eligibility(&candidate_list(&manual_job).await?, &lecturer).as_deref(),
            Some("eligible")
        );
        let manual_accepted = assign(&lecturer, &manual_job).await?;
        assert_eq!(manual_accepted["status"], "confirmed");
        let manual_claim_id = manual_accepted["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing manual_accepted claim_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select contract_id from public.job_claims where id={}",
                q(manual_claim_id)
            ))
            .await?,
            contract
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id={}",
                q(manual_claim_id)
            ))
            .await?,
            "2"
        );

        // A company file cannot replace the lecturer's own agreement and CV.
        // A cleared CV and a personal agreement are enough without topic matching.
        takeover_company_fixture(&db, &manager, &unrelated).await?;
        db.sql(&format!(
            "insert into public.contracts(user_id,status,effective_from,version)\n    values ({},'active','2039-01-01Z',1)",
            q(&company_lecturer)
        ))
        .await?;
        assert_eq!(
            claim(&company_lecturer, &company_job, None, 1).await?["status"],
            "prerequisite_missing"
        );
        assert_eq!(
            assign(&company_lecturer, &company_manual_job).await?["status"],
            "prerequisite_missing"
        );
        db.sql(&format!(
            "update public.contracts set status='expired' where user_id={}",
            q(&company_lecturer)
        ))
        .await?;
        takeover_company_fixture(&db, &manager, &company).await?;
        assert_eq!(
            find_eligibility(&candidate_list(&company_manual_job).await?, &lecturer).as_deref(),
            Some("not_eligible")
        );
        assert_eq!(
            assign_with_exception(&lecturer, &company_manual_job, None).await?["status"],
            "not_eligible"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims where job_id={}",
                q(&company_manual_job)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            claim(&company_lecturer, &company_job, None, 1).await?["status"],
            "prerequisite_missing"
        );
        takeover_lecturer_fixtures(&db, &[&company_lecturer], false).await?;
        db.sql(&format!(
            "update public.contracts set status='active' where user_id={}",
            q(&company_lecturer)
        ))
        .await?;
        for company_accepted in [
            claim(&company_lecturer, &company_job, None, 1).await?,
            assign(&company_lecturer, &company_manual_job).await?,
        ] {
            assert_eq!(company_accepted["status"], "confirmed");
            let claim_id = company_accepted["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing company_accepted claim_id"))?;
            assert_eq!(
                db.sql(&format!(
                    "select (contract_id is null)::text from public.job_claims where id={}",
                    q(claim_id)
                ))
                .await?,
                "false"
            );
        }
        assert_eq!(
            db.sql("select count(*) from public.assignment_sessions")
                .await?,
            "5"
        );
        db.sql(&format!(
            "\n    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)\n    values\n      ({admin_job_q},'Administrator example','Fictional','online','published',160,'EUR','fixed_total',160,'Terms',true),\n      ({overlap_job_q},'Overlapping example','Fictional','online','published',160,'EUR','fixed_total',160,'Terms',true);\n    insert into public.job_requirements(job_id,topic_id) values ({admin_job_q},{subject_q});\n    insert into public.job_sessions(job_id,starts_at,ends_at) values\n      ({admin_job_q},'2040-02-10 09:00Z','2040-02-10 10:00Z'),\n      ({admin_job_q},'2040-02-11 09:00Z','2040-02-11 10:00Z'),\n      ({overlap_job_q},'2040-02-10 09:30Z','2040-02-10 10:30Z');\n    insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,\n      platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,\n      pricing_mode,regular_percent,senior_percent,policy_version)\n      values ({admin_job_q},{company_q},160,160,75,120,40,40,'EUR','role_split',25,60,1);\n    insert into public.personal_events(user_id,title,starts_at,ends_at)\n      values ({manager_q},'Fictional private event','2040-02-11 09:30Z','2040-02-11 10:30Z');\n  ",
            admin_job_q = q(&admin_job),
            overlap_job_q = q(&overlap_job),
            subject_q = q(&subject),
            company_q = q(&company),
            manager_q = q(&manager),
        ))
        .await?;

        // The administrator's consent uses the same personal quote and revision as
        // the public detail. A conflict on even the last day prevents all writes.
        let admin_quote = db
            .actor_json(&manager, &format!("select public.job_detail({})", q(&admin_job)))
            .await?;
        assert_eq!(admin_quote["total_amount"].as_f64(), Some(40.0));
        assert_eq!(
            claim(&manager, &admin_job, None, 1).await?["status"],
            "terms_changed"
        );
        let admin_terms_version = admin_quote["terms_version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing admin_quote terms_version"))?;
        assert_eq!(
            claim(&manager, &admin_job, None, admin_terms_version).await?["status"],
            "conflict"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims where job_id={}",
                q(&admin_job)
            ))
            .await?,
            "0"
        );
        db.sql(&format!(
            "delete from public.personal_events where user_id={}",
            q(&manager)
        ))
        .await?;
        let admin_key = random_uuid();
        let admin_receipt =
            claim(&manager, &admin_job, Some(&admin_key), admin_terms_version).await?;
        assert_eq!(admin_receipt["status"], "confirmed");
        assert_eq!(
            claim(&manager, &admin_job, Some(&admin_key), admin_terms_version).await?,
            admin_receipt
        );
        let admin_claim_id = admin_receipt["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing admin_receipt claim_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select (contract_id is null and total_amount=40) from public.job_claims where id={}",
                q(admin_claim_id)
            ))
            .await?,
            "t"
        );
        assert_eq!(
            db.actor(
                &manager,
                &format!(
                    "select count(*) from public.assignment_sessions where claim_id={}",
                    q(admin_claim_id)
                )
            )
            .await?,
            "2"
        );
        let assigned_jobs = format!("array[{}::uuid,{}::uuid]", q(&direct), q(&admin_job));
        for projection in ["assignment_job_titles", "assignment_calendar_metadata"] {
            let own_assignments = db
                .actor_json(
                    &manager,
                    &format!("select public.{projection}({assigned_jobs})"),
                )
                .await?;
            let ids: Vec<String> = own_assignments
                .as_array()
                .ok_or_else(|| QaError::new("expected array"))?
                .iter()
                .filter_map(|item| item["id"].as_str().map(str::to_owned))
                .collect();
            assert_eq!(ids, vec![admin_job.clone()]);
        }
        assert_eq!(
            claim(&manager, &overlap_job, None, 1).await?["status"],
            "conflict"
        );
        assert_eq!(
            claim(&manager, &company_job, None, 1).await?["status"],
            "not_eligible"
        );

        // Staff can allocate an unpublished course order without exposing it.
        // Waiving a single allocation does not grant an account exemption.
        let unqualified = random_uuid();
        let private_draft = random_uuid();
        let conflicted_draft = random_uuid();
        let private_run = random_uuid();
        let conflicted_run = random_uuid();
        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at)\n      values ({unq_q}, {unq_email_q}, now());\n    insert into public.user_roles(user_id,role) values ({unq_q},'lecturer');\n    insert into public.course_runs(id,template_id)\n    values ({pr_run_q},{tpl_q}),({cf_run_q},{tpl_q});\n    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)\n    values\n      ({pr_draft_q},{pr_run_q},'Fictional private order','Fictional','online','draft',100,'EUR','fixed_total',100,'Terms',true),\n      ({cf_draft_q},{cf_run_q},'Fictional conflicting order','Fictional','online','draft',100,'EUR','fixed_total',100,'Terms',true);\n    insert into public.job_sessions(job_id,starts_at,ends_at) values\n      ({pr_draft_q},'2040-03-10 09:00Z','2040-03-10 10:00Z'),\n      ({cf_draft_q},'2040-03-10 09:30Z','2040-03-10 10:30Z');\n  ",
            unq_q = q(&unqualified),
            unq_email_q = q(&format!("{unqualified}@example.invalid")),
            pr_run_q = q(&private_run),
            cf_run_q = q(&conflicted_run),
            tpl_q = q(&template),
            pr_draft_q = q(&private_draft),
            cf_draft_q = q(&conflicted_draft),
        ))
        .await?;
        assert_eq!(
            find_eligibility(&candidate_list(&private_draft).await?, &unqualified).as_deref(),
            Some("exception_available")
        );
        let allocation_request = random_uuid();
        let allocated =
            assign_with_exception(&unqualified, &private_draft, Some(&allocation_request)).await?;
        assert_eq!(allocated["status"], "confirmed");
        assert_eq!(
            assign_with_exception(&unqualified, &private_draft, Some(&allocation_request)).await?,
            allocated
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id={}",
                q(&private_draft)
            ))
            .await?,
            "draft"
        );
        let allocated_claim_id = allocated["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing allocated claim_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.staff_assignment_requirement_overrides where claim_id={}",
                q(allocated_claim_id)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.actor(
                &manager,
                &format!("select public.takeover_exemption('lecturer',{})", q(&unqualified))
            )
            .await?,
            "f"
        );
        let existing_order = db
            .actor_json(
                &unqualified,
                &format!("select public.job_detail({})", q(&private_draft)),
            )
            .await?;
        assert_eq!(existing_order["id"], private_draft);
        let existing_calendar = db
            .actor_json(
                &unqualified,
                &format!(
                    "select public.assignment_calendar_metadata(array[{}::uuid])",
                    q(&private_draft)
                ),
            )
            .await?;
        let existing_calendar_ids: Vec<String> = existing_calendar
            .as_array()
            .ok_or_else(|| QaError::new("expected array"))?
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect();
        assert_eq!(existing_calendar_ids, vec![private_draft.clone()]);
        let err = db
            .actor(&lecturer, &format!("select public.job_detail({})", q(&private_draft)))
            .await
            .expect_err("expected 42501 or insufficient_privilege");
        assert!(
            err.matches("42501") || err.matches("insufficient_privilege"),
            "{err}"
        );
        db.actor(
            &unqualified,
            &format!(
                "select public.set_takeover_exemption('lecturer',{},true,false)",
                q(&unqualified)
            ),
        )
        .await
        .expect_err("expected rejection for non-staff takeover exemption");
        assert_eq!(
            assign_with_exception(&unqualified, &conflicted_draft, None).await?["status"],
            "conflict"
        );
        assert_eq!(
            db.actor(
                &manager,
                &format!(
                    "select public.set_takeover_exemption('lecturer',{},true,false)",
                    q(&unqualified)
                )
            )
            .await?,
            "t"
        );
        assert_eq!(
            db.actor(
                &manager,
                &format!("select public.takeover_exemption('lecturer',{})", q(&unqualified))
            )
            .await?,
            "t"
        );
        assert_eq!(
            find_eligibility(&candidate_list(&conflicted_draft).await?, &unqualified).as_deref(),
            Some("conflict")
        );
        assert_eq!(
            db.actor(
                &manager,
                &format!(
                    "select public.set_takeover_exemption('organisation',{},true,false)",
                    q(&company)
                )
            )
            .await?,
            "t"
        );

        // Senior-only accounts follow the same gates without a second lecturer
        // role, matching profile, document acknowledgement or manual exception.
        let senior = random_uuid();
        let senior_offer = random_uuid();
        let senior_manual = random_uuid();
        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at)\n      values ({senior_q},{senior_email_q},now());\n    insert into public.user_roles(user_id,role) values ({senior_q},'senior_lecturer');\n    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)\n      values ({offer_q},'Senior offer','Fictional','online','published',100,'EUR','fixed_total',100,'Terms',true),\n             ({manual_q},'Senior assignment','Fictional','online','published',100,'EUR','fixed_total',100,'Terms',true);\n    insert into public.job_sessions(job_id,starts_at,ends_at) values\n      ({offer_q},'2040-04-10 09:00Z','2040-04-10 10:00Z'),\n      ({manual_q},'2040-04-10 10:00Z','2040-04-10 11:00Z');\n    insert into public.job_requirements(job_id,topic_id) values\n      ({offer_q},{subject_q}),({manual_q},{subject_q});\n  ",
            senior_q = q(&senior),
            senior_email_q = q(&format!("{senior}@example.invalid")),
            offer_q = q(&senior_offer),
            manual_q = q(&senior_manual),
            subject_q = q(&subject),
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&senior], false).await?;
        assert_eq!(
            claim(&senior, &senior_offer, None, 1).await?["status"],
            "prerequisite_missing"
        );
        assert_eq!(
            assign(&senior, &senior_manual).await?["status"],
            "prerequisite_missing"
        );
        db.sql(&format!(
            "insert into public.contracts(user_id,status,effective_from,version)\n    values ({},'active','2039-01-01Z',1)",
            q(&senior)
        ))
        .await?;
        assert_eq!(
            claim(&senior, &senior_offer, None, 1).await?["status"],
            "confirmed"
        );
        assert_eq!(
            find_eligibility(&candidate_list(&senior_manual).await?, &senior).as_deref(),
            Some("eligible")
        );
        assert_eq!(
            assign(&senior, &senior_manual).await?["status"],
            "confirmed"
        );

        let additional: Vec<String> = (0..12).map(|_| random_uuid()).collect();
        let additional_jobs = additional
            .iter()
            .map(|id| {
                format!(
                    "({},'Fictional additional assignment','Fictional','online','published',100,'EUR','fixed_total',100,'Terms',true)",
                    q(id)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let additional_sessions = additional
            .iter()
            .enumerate()
            .map(|(i, id)| {
                format!(
                    "({},'2040-01-{} 09:00Z','2040-01-{} 10:00Z')",
                    q(id),
                    15 + i,
                    15 + i
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)\n    values {additional_jobs};\n    insert into public.job_sessions(job_id,starts_at,ends_at) values {additional_sessions}"
        ))
        .await?;
        for id in &additional {
            assert_eq!(claim(&lecturer, id, None, 1).await?["status"], "confirmed");
        }

        println!(
            "PASS lecturer and senior lecturer contracts, cleared CVs, 12 additional claims, staff allocation, calendar conflicts and idempotency"
        );
        Ok(())
    })
    .await
    .expect("db_course_takeover failed");
}
