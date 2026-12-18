//! Ported from `scripts/academy-administration-db-tests.mjs`.
//! Dedicated local actor and account provisioning on freshly replayed databases.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

async fn run_academy_administration_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_administration", move |db| async move {
        let edition = edition_owned.as_str();
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let learner = random_uuid();
        let outsider = random_uuid();

        let now = now_ms();
        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "ab".repeat(20),
            issued_at: date_offset(now, -2.0)?,
            starts_at: date_offset(now, -1.0)?,
            expires_at: date_offset(now, 10.0)?,
            grace_until: date_offset(now, 15.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 30,
                storage_bytes: 20_000_000,
                api_requests_per_minute: 60,
            },
        };
        let key = AcademyKeyPair::generate()?;
        let envelope = sign_academy_licence(&terms, &key.signing_key)?;
        let expected = AcademyExpected::from(&terms);

        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: envelope.clone(),
                public_key: key.verifying_key,
                expected: expected.clone(),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: None,
            },
        )
        .await?;
        configure_academy_course_access(
            &db,
            &AcademyCourseAccessOptions {
                envelope: envelope.clone(),
                public_key: key.verifying_key,
                expected: expected.clone(),
                now_ms: Some(now),
                enabled: true,
                release_pdf_brand: None,
            },
        )
        .await?;

        let actor_values = [&admin, &manager, &lecturer, &learner, &outsider]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n      insert into auth.users(id,email,email_confirmed_at) values\n        {actor_values};\n      insert into public.user_roles(user_id,role) values\n        ({adm},'admin'),({mgr},'management'),({lec},'lecturer'),({lrn},'participant'),({out},'client');",
            adm = q(&admin),
            mgr = q(&manager),
            lec = q(&lecturer),
            lrn = q(&learner),
            out = q(&outsider),
        ))
        .await?;

        let academy_validator = ContractValidator::academy();
        let rpc = |who: &str, name: &str, argument_list: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let name = name.to_owned();
            let rpc_path = format!("/rpc/{name}");
            let open_api_path = format!("/rest/v1/rpc/{name}");
            let stmt = format!(
                "\n        set local request.path={};\n        set local request.method='POST';\n        select public.require_portal_access();\n        select coalesce(public.{name}({argument_list})::text, 'null')",
                q(&rpc_path),
            );
            async move {
                let raw = db.actor(&who, &stmt).await?;
                let data: Value = serde_json::from_str(&raw)?;
                if academy_validator
                    .response_schema(&open_api_path, "post", 200)
                    .is_ok()
                {
                    academy_validator.validate_path_response(&open_api_path, "post", 200, &data)?;
                }
                Ok::<Value, QaError>(data)
            }
        };

        let directory = rpc(&admin, "academy_administration", "").await?;
        assert_eq!(directory["organisations"], json!([]));
        assert_eq!(directory["can_write"], true);
        assert_eq!(directory["can_create_management"], true);
        assert_eq!(
            rpc(&manager, "academy_administration", "").await?["can_create_management"],
            false
        );
        assert_eq!(rpc(&lecturer, "academy_administration", "").await?, Value::Null);
        assert_eq!(rpc(&learner, "academy_administration", "").await?, Value::Null);
        assert_eq!(rpc(&outsider, "academy_administration", "").await?, Value::Null);

        let request = random_uuid();
        let org_args = [q(&request), "'Fictional training team'".to_owned(), "'Asia/Kathmandu'".to_owned()]
            .join(",");
        let org = rpc(&manager, "academy_create_organisation", &org_args).await?;
        let org_id = org["id"].as_str().expect("org id").to_owned();
        assert!(!org_id.is_empty());
        assert_eq!(org["time_zone"], "Asia/Kathmandu");
        assert_eq!(
            rpc(&manager, "academy_create_organisation", &org_args).await?,
            org
        );
        let err = rpc(&lecturer, "academy_create_organisation", &org_args)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        assert_eq!(
            rpc(&admin, "academy_administration", "").await?["organisations"],
            json!([org])
        );

        let reserve = |who: &str,
                       request_id: &str,
                       email: &str,
                       role: &str,
                       company: Option<&str>,
                       mode: &str| {
            let args = [
                q(request_id),
                q(email),
                "'Fictional new learner'".to_owned(),
                q(role),
                match company {
                    Some(c) => q(c),
                    None => "null".to_owned(),
                },
                q(mode),
            ]
            .join(",");
            rpc(who, "reserve_academy_account", &args)
        };

        let finish = |creation: &str, user: Option<&str>, decision: &str| {
            let db = db.clone();
            let stmt = format!(
                "\n        begin; set local role service_role;\n        set local request.path='/rpc/finish_academy_account'; set local request.method='POST';\n        select public.require_portal_access();\n        select public.finish_academy_account({},{},{}); commit;",
                q(creation),
                match user {
                    Some(u) => q(u),
                    None => "null".to_owned(),
                },
                q(decision),
            );
            async move { db.sql_json(&stmt).await }
        };

        let account_request = random_uuid();
        let email = "new-learner@example.invalid";
        let err = reserve(
            &learner,
            &account_request,
            email,
            "participant",
            Some(&org_id),
            "invite",
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = reserve(&admin, &account_request, email, "admin", None, "password")
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let reservation = reserve(
            &admin,
            &account_request,
            email,
            "participant",
            Some(&org_id),
            "invite",
        )
        .await?;
        assert_eq!(reservation["status"], "reserved");
        let reservation_creation_id = reservation["creation_id"]
            .as_str()
            .expect("creation_id")
            .to_owned();

        let err = reserve(
            &manager,
            &random_uuid(),
            email,
            "participant",
            Some(&org_id),
            "invite",
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        assert_eq!(
            reserve(
                &admin,
                &account_request,
                email,
                "participant",
                Some(&org_id),
                "invite",
            )
            .await?["status"],
            "in_progress"
        );

        let user = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email) values({},{})",
            q(&user),
            q(email),
        ))
        .await?;

        let err = rpc(
            &admin,
            "finish_academy_account",
            &[q(&reservation_creation_id), q(&user), "'complete'".to_owned()].join(","),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = finish(&reservation_creation_id, Some(&learner), "complete")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        assert_eq!(
            finish(&reservation_creation_id, Some(&user), "complete").await?,
            json!({ "status": "created", "user_id": user })
        );
        assert_eq!(
            finish(&reservation_creation_id, Some(&user), "cleanup").await?,
            json!({ "status": "created", "user_id": user })
        );
        assert_eq!(
            reserve(
                &admin,
                &account_request,
                email,
                "participant",
                Some(&org_id),
                "invite",
            )
            .await?["user_id"],
            user
        );
        assert_eq!(
            db.sql(&format!(
                "select status from private.company_participant_memberships where organisation_id={} and user_id={}",
                q(&org_id),
                q(&user),
            ))
            .await?,
            "active"
        );
        let dir_after_user = rpc(&admin, "academy_administration", "").await?;
        let row = dir_after_user["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|account| account["id"].as_str() == Some(user.as_str()))
            .cloned()
            .expect("created user row present");
        assert_eq!(
            row,
            json!({
                "id": user,
                "display_name": "Fictional new learner",
                "active": true,
                "role": "participant",
                "confirmed": false,
                "management_delegated": false,
                "management_version": 0,
                "can_set_active": true,
                "can_set_management": false,
            })
        );

        let new_manager_email = "new-manager@example.invalid";
        let err = reserve(
            &manager,
            &random_uuid(),
            new_manager_email,
            "management",
            None,
            "password",
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let manager_request = reserve(
            &admin,
            &random_uuid(),
            new_manager_email,
            "management",
            None,
            "password",
        )
        .await?;
        let new_manager = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)\n      values({},{},now())",
            q(&new_manager),
            q(new_manager_email),
        ))
        .await?;
        assert_eq!(
            finish(
                manager_request["creation_id"].as_str().unwrap(),
                Some(&new_manager),
                "complete",
            )
            .await?,
            json!({ "status": "created", "user_id": new_manager })
        );
        assert_eq!(
            rpc(&new_manager, "academy_administration", "").await?["can_create_management"],
            false
        );

        let delegation = |who: &str, target: &str, enabled: bool, version: i64| {
            let args = [q(target), enabled.to_string(), version.to_string()].join(",");
            rpc(who, "academy_set_management", &args)
        };
        let activation = |who: &str, target: &str, enabled: bool, expected_active: bool| {
            let args = [q(target), enabled.to_string(), expected_active.to_string()].join(",");
            rpc(who, "academy_set_member_active", &args)
        };

        for denied in [
            delegation(&manager, &lecturer, true, 0).await,
            delegation(&outsider, &lecturer, true, 0).await,
            delegation(&admin, &learner, true, 0).await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }

        db.sql(&format!(
            "update auth.users set email_confirmed_at=null where id={}",
            q(&admin),
        ))
        .await?;
        let err = delegation(&admin, &lecturer, true, 0)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        db.sql(&format!(
            "update auth.users set email_confirmed_at=now() where id={}",
            q(&admin),
        ))
        .await?;

        let granted = delegation(&admin, &lecturer, true, 0).await?;
        assert_eq!(granted["role"], "management");
        assert_eq!(granted["management_delegated"], true);
        assert_eq!(granted["management_version"], 1);
        assert_eq!(
            rpc(&lecturer, "academy_administration", "").await?["can_create_management"],
            false
        );
        assert_eq!(
            db.sql(&format!(
                "select string_agg(role,',' order by role) from public.user_roles where user_id={}",
                q(&lecturer),
            ))
            .await?,
            "lecturer,management"
        );

        let err = delegation(&admin, &lecturer, true, 0)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "expected PT409, got {err}");
        for denied in [
            activation(&manager, &lecturer, false, true).await,
            activation(&admin, &admin, false, true).await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }
        assert_eq!(
            activation(&admin, &lecturer, false, true).await?["active"],
            false
        );
        let err = rpc(&lecturer, "academy_administration", "")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let revoked = delegation(&admin, &lecturer, false, 1).await?;
        assert_eq!(revoked["role"], "lecturer");
        assert_eq!(revoked["management_version"], 2);
        assert_eq!(
            activation(&admin, &lecturer, true, false).await?["active"],
            true
        );
        assert_eq!(rpc(&lecturer, "academy_administration", "").await?, Value::Null);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from auth.users where id={}",
                q(&lecturer),
            ))
            .await?,
            "1"
        );

        let template = random_uuid();
        let run = random_uuid();
        db.sql(&format!(
            "insert into public.course_templates(id,title) values({tpl},'Retained local course');\n      insert into public.course_runs(id,template_id,organisation_id) values({run},{tpl},{org});\n      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)\n        values({run},{usr},'enrolled',{adm});\n      update auth.users set email_confirmed_at=now() where id={usr}",
            tpl = q(&template),
            run = q(&run),
            org = q(&org_id),
            usr = q(&user),
            adm = q(&admin),
        ))
        .await?;
        assert_eq!(
            activation(&new_manager, &user, false, true).await?["active"],
            false
        );
        let err = rpc(&user, "academy_administration", "")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        assert_eq!(
            activation(&new_manager, &user, true, false).await?["active"],
            true
        );
        assert_eq!(rpc(&user, "academy_administration", "").await?, Value::Null);
        assert_eq!(
            db.sql(&format!(
                "select status from public.course_enrolments where course_run_id={} and user_id={}",
                q(&run),
                q(&user),
            ))
            .await?,
            "enrolled"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from private.company_participant_memberships where organisation_id={} and user_id={}",
                q(&org_id),
                q(&user),
            ))
            .await?,
            "active"
        );
        let err = activation(&new_manager, &manager, false, true)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let contact_email = "company-contact@example.invalid";
        let err = reserve(
            &new_manager,
            &random_uuid(),
            contact_email,
            "client",
            Some(&org_id),
            "invite",
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let contact_request = reserve(
            &admin,
            &random_uuid(),
            contact_email,
            "client",
            Some(&org_id),
            "invite",
        )
        .await?;
        let contact = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values({},{},now())",
            q(&contact),
            q(contact_email),
        ))
        .await?;
        assert_eq!(
            finish(
                contact_request["creation_id"].as_str().unwrap(),
                Some(&contact),
                "complete",
            )
            .await?["status"],
            "created"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.client_organisation_memberships where user_id={} and organisation_id={} and removed_at is null",
                q(&contact),
                q(&org_id),
            ))
            .await?,
            "1"
        );
        let admin_dir = rpc(&admin, "academy_administration", "").await?;
        assert_eq!(
            admin_dir["accounts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"].as_str() == Some(contact.as_str()))
                .and_then(|item| item["role"].as_str()),
            Some("client")
        );
        let mgr_dir = rpc(&new_manager, "academy_administration", "").await?;
        assert!(
            !mgr_dir["accounts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["id"].as_str() == Some(contact.as_str()))
        );
        let err = activation(&new_manager, &contact, false, true)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let foreign_company = random_uuid();
        let foreign_run = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name) values({fc},'Unrelated training company');\n      insert into public.course_runs(id,template_id,organisation_id) values({fr},{tpl},{fc});",
            fc = q(&foreign_company),
            fr = q(&foreign_run),
            tpl = q(&template),
        ))
        .await?;

        let company_command = |creator: &str, req: &str, address: &str, course: &str| {
            format!(
                "public.reserve_academy_company_invitation({},{},{},'Fictional invited learner',{})",
                q(creator),
                q(req),
                q(address),
                q(course),
            )
        };
        let company_invite = |creator: &str, req: &str, address: &str, course: &str| {
            let db = db.clone();
            let cmd = company_command(creator, req, address, course);
            let stmt = format!(
                "\n      begin; set local role service_role; set local request.path='/rpc/reserve_academy_company_invitation';\n      set local request.method='POST'; select public.require_portal_access();\n      select {cmd}; commit;"
            );
            async move { db.sql_json(&stmt).await }
        };

        let company_request = random_uuid();
        let company_learner_email = "company-learner@example.invalid";
        let err = db
            .actor(
                &contact,
                &format!(
                    "select {}",
                    company_command(&contact, &company_request, company_learner_email, &run)
                ),
            )
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        for denied in [
            company_invite(&contact, &company_request, company_learner_email, &foreign_run).await,
            company_invite(&lecturer, &company_request, company_learner_email, &run).await,
            reserve(
                &contact,
                &company_request,
                company_learner_email,
                "participant",
                Some(&org_id),
                "invite",
            )
            .await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }

        let signed_company_request =
            company_invite(&contact, &company_request, company_learner_email, &run).await?;
        assert_eq!(signed_company_request["status"], "reserved");
        assert_eq!(
            company_invite(&contact, &company_request, company_learner_email, &run).await?
                ["status"],
            "in_progress"
        );
        assert_eq!(
            company_invite(&contact, &random_uuid(), company_learner_email, &run).await?,
            json!({ "status": "requested" })
        );
        let err = company_invite(&contact, &company_request, "changed@example.invalid", &run)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        let phone_learner = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email) values({},{})",
            q(&phone_learner),
            q(company_learner_email),
        ))
        .await?;
        assert_eq!(
            finish(
                signed_company_request["creation_id"].as_str().unwrap(),
                Some(&phone_learner),
                "complete",
            )
            .await?["status"],
            "created"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_participant_memberships where user_id={} and organisation_id={} and status='active'",
                q(&phone_learner),
                q(&org_id),
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_enrolments where user_id={}",
                q(&phone_learner),
            ))
            .await?,
            "0"
        );

        let pending_company_email = "company-revoked@example.invalid";
        let pending_company =
            company_invite(&contact, &random_uuid(), pending_company_email, &run).await?;
        let pending_creation_id = pending_company["creation_id"].as_str().unwrap();
        let pending_learner = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email) values({pl},{pce});\n      update public.client_organisation_memberships set removed_at=now() where user_id={cnt} and organisation_id={org}",
            pl = q(&pending_learner),
            pce = q(pending_company_email),
            cnt = q(&contact),
            org = q(&org_id),
        ))
        .await?;
        let err = finish(pending_creation_id, Some(&pending_learner), "complete")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        assert_eq!(
            finish(pending_creation_id, Some(&pending_learner), "cleanup").await?["status"],
            "cleanup"
        );
        db.sql(&format!(
            "delete from auth.users where id={pl};\n      update public.client_organisation_memberships set removed_at=null where user_id={cnt} and organisation_id={org};\n      update private.academy_account_requests set created_at=now()-interval '16 minutes' where email={ce};",
            pl = q(&pending_learner),
            cnt = q(&contact),
            org = q(&org_id),
            ce = q(contact_email),
        ))
        .await?;
        assert_eq!(
            finish(pending_creation_id, Some(&pending_learner), "discard").await?["status"],
            "failed"
        );

        let revoked_admin = random_uuid();
        let revoked_manager = random_uuid();
        let manager_to_create = "reserved-management@example.invalid";
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)\n      values({ra},'revoked-admin@example.invalid',now());\n      insert into public.user_roles(user_id,role)\n        values({ra},'admin'),({ra},'management')",
            ra = q(&revoked_admin),
        ))
        .await?;
        let pending_manager = reserve(
            &revoked_admin,
            &random_uuid(),
            manager_to_create,
            "management",
            None,
            "password",
        )
        .await?;
        let pending_mgr_creation_id = pending_manager["creation_id"].as_str().unwrap();
        db.sql(&format!(
            "delete from public.user_roles where user_id={ra} and role='admin';\n      insert into auth.users(id,email,email_confirmed_at) values({rm},{mtc},now())",
            ra = q(&revoked_admin),
            rm = q(&revoked_manager),
            mtc = q(manager_to_create),
        ))
        .await?;
        let err = finish(pending_mgr_creation_id, Some(&revoked_manager), "complete")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        assert_eq!(
            finish(pending_mgr_creation_id, Some(&revoked_manager), "cleanup").await?,
            json!({ "status": "cleanup", "user_id": revoked_manager })
        );
        db.sql(&format!(
            "delete from auth.users where id={}",
            q(&revoked_manager),
        ))
        .await?;
        assert_eq!(
            finish(pending_mgr_creation_id, Some(&revoked_manager), "discard").await?,
            json!({ "status": "failed" })
        );

        let late_email = "revoked-creator@example.invalid";
        let late = reserve(
            &manager,
            &random_uuid(),
            late_email,
            "lecturer",
            None,
            "password",
        )
        .await?;
        let late_creation_id = late["creation_id"].as_str().unwrap();
        let late_user = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values({lu},{le},now());\n      update public.profiles set active=false where id={mgr}",
            lu = q(&late_user),
            le = q(late_email),
            mgr = q(&manager),
        ))
        .await?;
        let err = finish(late_creation_id, Some(&late_user), "complete")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        assert_eq!(
            finish(late_creation_id, Some(&late_user), "cleanup").await?,
            json!({ "status": "cleanup", "user_id": late_user })
        );
        let err = finish(late_creation_id, Some(&late_user), "discard")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        db.sql(&format!("delete from auth.users where id={}", q(&late_user)))
            .await?;
        assert_eq!(
            finish(late_creation_id, Some(&late_user), "discard").await?,
            json!({ "status": "failed" })
        );

        let invite = |addr: &str| reserve(&admin, &random_uuid(), addr, "lecturer", None, "invite");
        for index in 1..=4 {
            let address = format!("budget-{index}@example.invalid");
            assert_eq!(invite(&address).await?["status"], "reserved");
            db.sql(&format!(
                "update private.academy_account_requests set status='failed' where email={}",
                q(&address),
            ))
            .await?;
            if index == 1 {
                let err = invite(&address).await.expect_err("expected PT429");
                assert!(err.matches("PT429"), "expected PT429, got {err}");
            }
        }
        let err = invite("over-actor-budget@example.invalid")
            .await
            .expect_err("expected PT429");
        assert!(err.matches("PT429"), "expected PT429, got {err}");
        db.sql(&format!(
            "update private.academy_account_requests set created_at=now()-interval '16 minutes' where mode='invite';\n      insert into private.academy_account_requests(installation_id,actor_id,request_id,email,display_name,role,mode,status)\n      select {},gen_random_uuid(),gen_random_uuid(),'budget-peer-'||number||'@example.invalid',\n        'Fictional previous invitation','lecturer','invite','failed' from generate_series(1,20) number;",
            q(&terms.installation_id),
        ))
        .await?;
        let err = invite("over-installation-budget@example.invalid")
            .await
            .expect_err("expected PT429");
        assert!(err.matches("PT429"), "expected PT429, got {err}");

        let mut grace = terms.clone();
        grace.issued_at = date_offset(now, -1.9)?;
        grace.starts_at = date_offset(now, -1.8)?;
        grace.expires_at = date_offset(now, -0.5)?;
        grace.grace_until = date_offset(now, 2.0)?;
        let grace_json = serde_json::to_string(&grace)?;
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb)",
            q(&grace_json),
        ))
        .await?;
        assert_eq!(
            rpc(&admin, "academy_administration", "").await?["can_write"],
            false
        );
        for denied in [
            company_invite(&contact, &random_uuid(), "grace-invite@example.invalid", &run).await,
            activation(&admin, &new_manager, false, true).await,
            delegation(&admin, &lecturer, true, 2).await,
            rpc(&admin, "academy_create_organisation", &org_args).await,
            reserve(
                &admin,
                &random_uuid(),
                "grace@example.invalid",
                "lecturer",
                None,
                "password",
            )
            .await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }

        configure_academy_course_access(
            &db,
            &AcademyCourseAccessOptions {
                envelope,
                public_key: key.verifying_key,
                expected,
                now_ms: Some(now),
                enabled: false,
                release_pdf_brand: None,
            },
        )
        .await?;
        let err = rpc(&admin, "academy_administration", "")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        println!(
            "PASS {edition} local administration, current management authority, retained identity and membership, deactivation and reactivation, licence grace and revocation cleanup"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_administration() {
    if !qa::require_portal_test_mode("db_academy_administration") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        run_academy_administration_edition(edition)
            .await
            .expect("db_academy_administration failed");
    }
}
