//! Ported from `scripts/platform-lms-db-tests.mjs`.
//! Check the internal LMS switch against real native ownership, role and edition boundaries.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_matches_42501_lms_off(err: &QaError) {
    let idx = err
        .message
        .find("42501")
        .unwrap_or_else(|| panic!("expected 42501.*platform_lms_off, got: {err}"));
    assert!(
        err.message[idx..].contains("platform_lms_off"),
        "expected 42501.*platform_lms_off, got: {err}"
    );
}

async fn read_rpc(db: &TestDatabase, id: &str, call: &str) -> Result<Value, QaError> {
    db.actor_json(id, &format!("select public.{call};")).await
}

async fn capability(db: &TestDatabase) -> Result<Value, QaError> {
    db.sql_json("begin; set local role anon; select public.installation_capabilities(); commit;")
        .await
}

#[tokio::test]
async fn db_platform_lms() {
    if !qa::require_portal_test_mode("db_platform_lms") {
        return;
    }

    with_default_test_database("platform_lms", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let company = random_uuid();
        let standard = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let client = random_uuid();
        let document = random_uuid();
        let version = random_uuid();
        let resource = random_uuid();
        let learner = random_uuid();
        let learner_membership = random_uuid();
        let lecturer = random_uuid();
        let session = random_uuid();
        let filled_job = random_uuid();
        let open_job = random_uuid();
        let contact = random_uuid();

        let sha_c = "c".repeat(64);
        db.sql(&format!(
            "
    insert into auth.users(id,email) values
      ({admin},'lms-admin@example.invalid'),
      ({manager},'lms-manager@example.invalid'),
      ({client},'lms-client@example.invalid'),
      ({learner},'lms-learner@example.invalid'),
      ({lecturer},'lms-lecturer@example.invalid');
    update auth.users set email_confirmed_at=now() where id={learner};
    insert into public.user_roles(user_id,role) values
      ({admin},'admin'),({manager},'management'),({client},'client'),
      ({learner},'participant'),({lecturer},'lecturer');
    insert into public.organisations(id,name) values
      ({company},'Fictional Premium company'),({standard},'Fictional Standard company');
    insert into public.client_organisation_memberships(user_id,organisation_id) values ({client},{company});
    insert into private.company_premium_settings(organisation_id,enabled) values ({company},true);
    insert into public.organisation_contacts(id,organisation_id,name) values({contact},{company},'Fictional dispatch contact');
    insert into public.course_templates(id,title,owner_organisation_id)
      values ({template},'Fictional course',{company});
    insert into public.course_runs(id,template_id,organisation_id,published)
      values ({run},{template},{company},true);
    insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
      values ({learner_membership},{company},{admin},{req_id},
        (select luminovia_user_id from public.profiles where id={learner}),{learner},'accepted',now()+interval '1 day');
    insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)
      values ({company},{learner},'active',{learner_membership},{admin},now(),1);
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values ({run},{learner},'enrolled',{admin});
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values ({session},{run},now()+interval '2 days',now()+interval '2 days 1 hour');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values ({filled_job},{run},'Fictional filled position','Fictional company','online','filled',100,'EUR','fixed_total',100,'Fictional terms'),
        ({open_job},{run},'Fictional open position','Fictional company','online','published',100,'EUR','fixed_total',100,'Fictional terms');
    insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
      select job.id,s.id,s.starts_at,s.ends_at from public.course_sessions s
      cross join public.jobs job where s.id={session} and job.id in ({filled_job},{open_job});
    insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
      values ({filled_job},{lecturer},{claim_key},100,'EUR','fixed_total',100,'Fictional terms',1);
    insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)
      values ({document},{admin},{admin},'personal','material','Fictional handout.pdf','application/pdf',20,'clean',{doc_client});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
      values ({version},{document},{admin},{ver_client},1,'fixture/handout.pdf','Fictional handout.pdf','application/pdf',20,'clean',{sha});
    update public.documents set current_version_id={version} where id={document};
    insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
      values ({resource},{run},{version},'staff','material',{admin});
  ",
            admin = q(&admin),
            manager = q(&manager),
            client = q(&client),
            learner = q(&learner),
            lecturer = q(&lecturer),
            company = q(&company),
            standard = q(&standard),
            contact = q(&contact),
            template = q(&template),
            run = q(&run),
            learner_membership = q(&learner_membership),
            req_id = q(&random_uuid()),
            session = q(&session),
            filled_job = q(&filled_job),
            open_job = q(&open_job),
            claim_key = q(&random_uuid()),
            document = q(&document),
            doc_client = q(&random_uuid()),
            version = q(&version),
            ver_client = q(&random_uuid()),
            sha = q(&sha_c),
            resource = q(&resource),
        ))
        .await?;
        for org_id in [&company, &standard] {
            let doc_id = random_uuid();
            let ver_id = random_uuid();
            let c_id = random_uuid();
            let digest = "a".repeat(64);
            db.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values ({0},{1},{1},'personal','organisation_contract','Fictional company agreement.pdf','application/pdf',1,'clean',{2});
                 insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version) values ({3},{0},{1},{2},1,{4},'Fictional company agreement.pdf','application/pdf',1,'clean',{5},'Luminovia file format validation v1');
                 update public.documents set current_version_id={3} where id={0};
                 insert into private.organisation_contract_files(document_id,version_id,organisation_id,expected_sha256,retained_at) values ({0},{3},{6},{5},clock_timestamp());",
                q(&doc_id),
                q(&client),
                q(&c_id),
                q(&ver_id),
                q(&format!("{client}/{ver_id}")),
                q(&digest),
                q(org_id),
            ))
            .await?;
        }

        let plan = |operations: Value, request: &str, apply: bool| {
            let db = db.clone();
            let admin = admin.clone();
            let request = request.to_owned();
            async move {
                let doc = json!({
                    "format": "luminovia.platform.plan",
                    "version": 1,
                    "operations": operations,
                })
                .to_string();
                read_rpc(
                    &db,
                    &admin,
                    &format!(
                        "platform_json_plan({}::jsonb,{},{apply})",
                        q(&doc),
                        q(&request)
                    ),
                )
                .await
            }
        };
        let targets = |kind: &str| {
            let db = db.clone();
            let admin = admin.clone();
            let kind = kind.to_owned();
            async move {
                read_rpc(
                    &db,
                    &admin,
                    &format!("platform_json_targets({},null,null,20)", q(&kind)),
                )
                .await
            }
        };
        let class_request = random_uuid();
        let class_create = json!([
            {
                "key": "newClass",
                "kind": "company_class",
                "action": "create",
                "values": { "organisation_id": company, "name": "Fictional learner class" },
            }
        ]);
        let class_receipt = plan(class_create.clone(), &class_request, true).await?;
        let class_id = class_receipt["results"][0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing class_id"))?
            .to_owned();
        let class_read = json!([
            { "key": "classRead", "kind": "company_class", "action": "read", "id": class_id }
        ]);
        let series_classes = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let company = company.clone();
            async move { read_rpc(&db, &who, &format!("course_series_classes({})", q(&company))).await }
        };
        let plan_series = |class_id_opt: Option<&str>, who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let company = company.clone();
            let template = template.clone();
            let class_id_val = class_id_opt.map(|s| Value::String(s.to_owned())).unwrap_or(Value::Null);
            async move {
                let runs: Vec<Value> = ["04", "05"]
                    .into_iter()
                    .map(|day| {
                        json!({
                            "delivery_type": "online",
                            "venue": "",
                            "class_id": class_id_val,
                            "sessions": [
                                {
                                    "starts_at": format!("2070-05-{day}T08:00:00Z"),
                                    "ends_at": format!("2070-05-{day}T10:00:00Z"),
                                }
                            ],
                        })
                    })
                    .collect();
                let runs_json = serde_json::to_string(&runs)?;
                read_rpc(
                    &db,
                    &who,
                    &format!(
                        "plan_course_series({},{},'Europe/Berlin',{}::jsonb,null)",
                        q(&company),
                        q(&template),
                        q(&runs_json),
                    ),
                )
                .await
            }
        };
        let contact_read = json!([
            {
                "key": "contactRead",
                "kind": "company_contact",
                "action": "read",
                "id": contact,
            }
        ]);
        let change = |enabled: bool, version_num: i64, id: &str| {
            let db = db.clone();
            let id = id.to_owned();
            async move {
                read_rpc(
                    &db,
                    &id,
                    &format!("set_platform_lms_enabled({enabled},{version_num})"),
                )
                .await
            }
        };
        let workspace = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                read_rpc(
                    &db,
                    &who,
                    &format!("course_workspace({},'browser')", q(&run)),
                )
                .await
            }
        };
        let material = || {
            let db = db.clone();
            let admin = admin.clone();
            let resource = resource.clone();
            async move {
                read_rpc(
                    &db,
                    &admin,
                    &format!("course_document_access('resource',{})", q(&resource)),
                )
                .await
            }
        };

        assert_eq!(capability(&db).await?["lms_available"], true);
        assert_eq!(
            plan(class_read.clone(), &random_uuid(), false).await?["results"][0]["values"]["name"],
            "Fictional learner class"
        );
        assert_eq!(
            targets("company_class").await?["items"],
            json!([{ "id": class_id, "label": "Fictional learner class" }])
        );
        assert!(
            targets("company_lms").await?["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["id"] == company))
        );
        assert_eq!(
            series_classes(&admin).await?,
            json!([{ "id": class_id, "name": "Fictional learner class" }])
        );
        assert_eq!(
            plan_series(Some(&class_id), &admin).await?["conflicts"],
            json!([])
        );
        assert_eq!(series_classes(&client).await?, series_classes(&admin).await?);
        assert_eq!(
            plan_series(Some(&class_id), &client).await?["conflicts"],
            json!([])
        );
        assert_eq!(
            read_rpc(&db, &admin, "platform_lms_settings()").await?,
            json!({ "enabled": true, "version": 0 })
        );
        assert_eq!(workspace(&admin).await?["lms_enabled"], true);
        assert_eq!(workspace(&learner).await?["title"], "Fictional course");
        let shared_schedule_editable = || {
            let db = db.clone();
            let run = run.clone();
            async move {
                db.sql(&format!("select private.shared_linked_schedule_editable({})", q(&run)))
                    .await
            }
        };
        assert_eq!(shared_schedule_editable().await?, "t");
        assert_eq!(material().await?["id"], version);
        let webhook = |version_expr: &str| {
            let db = db.clone();
            let company = company.clone();
            let version_expr = version_expr.to_owned();
            async move {
                db.sql(&format!(
                    "select private.company_course_webhook_premium_current({},{version_expr})",
                    q(&company),
                ))
                .await
            }
        };
        assert_eq!(webhook("0").await?, "t");
        let err = change(false, 0, &manager)
            .await
            .expect_err("manager cannot toggle platform LMS");
        assert!(err.matches("42501"), "{err}");
        let err = read_rpc(&db, &client, "platform_lms_settings()")
            .await
            .expect_err("client cannot read platform LMS settings");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            change(false, 0, &admin).await?,
            json!({ "enabled": false, "version": 1 })
        );
        assert_eq!(
            change(false, 0, &admin).await?,
            json!({ "enabled": false, "version": 1 })
        );
        let err = change(true, 0, &admin)
            .await
            .expect_err("stale version rejected");
        assert!(err.matches("40001"), "{err}");

        let off = capability(&db).await?;
        assert_eq!(off["lms_available"], false);
        assert_eq!(off["company_premium_switch_available"], false);
        assert_eq!(off["marketplace_available"], true);

        // Shared JSON endpoints must check the actual resource type, also on a saved receipt.
        let err = targets("company_class")
            .await
            .expect_err("company_class targets blocked when LMS off");
        assert_matches_42501_lms_off(&err);
        let err = targets("company_lms")
            .await
            .expect_err("company_lms targets blocked when LMS off");
        assert_matches_42501_lms_off(&err);
        let err = plan(class_read.clone(), &random_uuid(), false)
            .await
            .expect_err("class read blocked when LMS off");
        assert_matches_42501_lms_off(&err);
        let err = plan(class_create.clone(), &class_request, true)
            .await
            .expect_err("class create receipt blocked when LMS off");
        assert_matches_42501_lms_off(&err);
        for kind in [
            "course_exam_configuration",
            "course_quiz_draft",
            "course_curriculum_draft",
        ] {
            let err = plan(
                json!([{ "key": "courseRead", "kind": kind, "action": "read", "id": run }]),
                &random_uuid(),
                false,
            )
            .await
            .expect_err("course LMS kind blocked when LMS off");
            assert_matches_42501_lms_off(&err);
        }
        assert_eq!(
            plan(contact_read, &random_uuid(), false).await?["results"][0]["values"]["name"],
            "Fictional dispatch contact"
        );
        assert_eq!(
            targets("company_contact").await?["items"],
            json!([{ "id": contact, "label": "Fictional dispatch contact" }])
        );
        assert_eq!(series_classes(&admin).await?, json!([]));
        let err = plan_series(Some(&class_id), &admin)
            .await
            .expect_err("plan_series with class_id blocked when LMS off");
        assert_matches_42501_lms_off(&err);
        assert_eq!(plan_series(None, &admin).await?["conflicts"], json!([]));
        assert_eq!(webhook("0").await?, "f");
        assert_eq!(webhook("null").await?, "t");
        assert_eq!(
            db.sql(&format!(
                "select private.standard_lms_read_enabled({})",
                q(&standard)
            ))
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.company_premium_enabled({})",
                q(&company)
            ))
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select enabled and activation from private.company_premium_settings where organisation_id={}",
                q(&company)
            ))
            .await?,
            "t"
        );
        let ws_admin = workspace(&admin).await?;
        assert_eq!(ws_admin["title"], "Fictional course");
        assert_eq!(ws_admin["lms_enabled"], false);
        let err = workspace(&learner)
            .await
            .expect_err("learner workspace blocked when LMS off");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(shared_schedule_editable().await?, "t");
        assert_eq!(ws_admin["resources"], json!([]));
        assert_eq!(ws_admin["share_options"], json!([]));
        let err = material().await.expect_err("material access blocked");
        assert!(err.matches("42501"), "{err}");
        let err = read_rpc(&db, &admin, "my_course_workspaces()")
            .await
            .expect_err("my_course_workspaces blocked");
        assert!(err.matches("42501"), "{err}");
        let err = read_rpc(&db, &admin, "search_course_materials(null,'',null,0)")
            .await
            .expect_err("search_course_materials blocked");
        assert!(err.matches("42501"), "{err}");
        let err = read_rpc(&db, &admin, &format!("course_statistics({})", q(&run)))
            .await
            .expect_err("course_statistics blocked");
        assert!(err.matches("42501"), "{err}");
        let err = read_rpc(
            &db,
            &admin,
            &format!("save_company_dispatch_class({},null,'Class',null)", q(&company)),
        )
        .await
        .expect_err("save_company_dispatch_class blocked");
        assert!(err.matches("42501"), "{err}");
        let err = read_rpc(
            &db,
            &client,
            &format!(
                "set_company_lms_activation({},'activation',false,1)",
                q(&company)
            ),
        )
        .await
        .expect_err("set_company_lms_activation blocked");
        assert!(err.matches("42501"), "{err}");
        let err = read_rpc(
            &db,
            &admin,
            &format!(
                "set_company_premium({},false,1,{})",
                q(&company),
                q(&random_uuid())
            ),
        )
        .await
        .expect_err("set_company_premium blocked");
        assert!(err.matches("42501"), "{err}");
        let err = read_rpc(&db, &admin, &format!("retained_company_lms({})", q(&company)))
            .await
            .expect_err("retained_company_lms blocked");
        assert!(err.matches("42501"), "{err}");
        let err = read_rpc(
            &db,
            &admin,
            &format!(
                "inspect_retained_course_attendance({},{},'Fictional inspection',null,null,null)",
                q(&company),
                q(&run)
            ),
        )
        .await
        .expect_err("inspect_retained_course_attendance blocked");
        assert!(err.matches("42501"), "{err}");

        let directory = read_rpc(
            &db,
            &admin,
            &format!("company_class_directory({})", q(&company)),
        )
        .await?;
        assert_eq!(directory["classes"], json!([]));
        let contact_ids: Vec<&str> = directory["contacts"]
            .as_array()
            .ok_or_else(|| QaError::new("directory.contacts must be array"))?
            .iter()
            .filter_map(|c| c["id"].as_str())
            .collect();
        assert_eq!(contact_ids, vec![contact.as_str()]);

        let analytics = read_rpc(&db, &manager, "learning_analytics_access()").await?;
        assert_eq!(analytics["staff"], false);
        assert_eq!(analytics["organisations"], json!([]));

        for path in [
            "/rpc/course_assignments",
            "/rpc/course_competencies",
            "/rpc/course_submissions",
            "/rpc/course_evaluations",
            "/rpc/course_content_action",
            "/rpc/course_welcome_content",
            "/rpc/learning_programs",
            "/rpc/learning_analytics_report",
            "/rpc/search_course_materials",
        ] {
            let err = db
                .actor(
                    &admin,
                    &format!(
                        "set local request.path={}; set local request.method='POST'; select public.require_portal_access();",
                        q(path)
                    ),
                )
                .await
                .expect_err(&format!("expected platform_lms_off for {path}"));
            assert!(err.matches("platform_lms_off"), "{path}: {err}");
        }
        for path in [
            "/rpc/installation_capabilities",
            "/rpc/assignment_changes",
            "/rpc/course_workspace",
            "/rpc/finance_summary",
            "/rpc/platform_lms_settings",
        ] {
            db.actor(
                &admin,
                &format!(
                    "set local request.path={}; set local request.method='POST'; select public.require_portal_access();",
                    q(path)
                ),
            )
            .await?;
        }

        assert_eq!(
            db.sql("select count(*) from private.administration_activity where action='platform.lms_changed'")
                .await?,
            "1"
        );
        assert_eq!(
            change(true, 1, &admin).await?,
            json!({ "enabled": true, "version": 2 })
        );
        assert_eq!(
            plan(class_create, &class_request, true).await?,
            class_receipt
        );
        assert_eq!(
            plan(class_read, &random_uuid(), false).await?["results"][0]["id"],
            class_id
        );
        db.sql(&format!(
            "insert into public.client_organisation_memberships(user_id, organisation_id)
    values ({}, {})",
            q(&client),
            q(&standard)
        ))
        .await?;
        assert_eq!(series_classes(&client).await?, json!([]));
        let err = plan_series(Some(&class_id), &client)
            .await
            .expect_err("client cannot plan series with class from another org");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(plan_series(None, &client).await?["conflicts"], json!([]));
        assert_eq!(workspace(&learner).await?["title"], "Fictional course");
        assert_eq!(material().await?["id"], version);
        assert_eq!(capability(&db).await?["lms_available"], true);
        assert_eq!(
            db.sql(&format!(
                "select private.standard_lms_read_enabled({})",
                q(&standard)
            ))
            .await?,
            "t"
        );
        assert_eq!(
            db.sql("select count(*) from private.administration_activity where action='platform.lms_changed'")
                .await?,
            "2"
        );
        println!(
            "PASS site switch authorization, revisions, effective tenant access, public capabilities, native LMS routes, retained material and unaffected core"
        );
        Ok(())
    })
    .await
    .expect("db_platform_lms failed");
}

#[tokio::test]
async fn db_platform_lms_dedicated() {
    if !qa::require_portal_test_mode("db_platform_lms_dedicated") {
        return;
    }

    with_default_test_database("platform_lms_dedicated", |db| async move {
        let installation = random_uuid();
        db.sql(&format!(
            "select private.provision_customer_installation({},'customer-self-hosted');",
            q(&installation),
        ))
        .await?;
        assert_eq!(db.sql("select private.platform_lms_enabled()").await?, "t");
        let capability = db
            .sql_json("select public.installation_capabilities()")
            .await?;
        assert_eq!(capability["installation_id"], installation);
        assert_eq!(capability["company_premium_switch_available"], false);
        assert_eq!(capability["licence_status"], "unlicensed");
        println!("PASS dedicated provisioning and licence projection remain independent");
        Ok(())
    })
    .await
    .expect("db_platform_lms_dedicated failed");
}
