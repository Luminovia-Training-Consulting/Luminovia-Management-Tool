//! Ported from `scripts/course-classes-db-tests.mjs`.
//! Verifies private class scope, multiple courses, stale writes, audit,
//! no implicit enrolments, and current entitlements across editions.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn date_offset(now: i64, days: i64) -> Result<String, QaError> {
    format_utc_millis(now + days * 86_400_000)
}

fn validate_rpc_result(edition: &str, endpoint: &str, payload: &Value) -> Result<(), QaError> {
    let validator = if edition == "internal" {
        ContractValidator::portal()
    } else {
        ContractValidator::academy()
    };
    validator.validate_rpc_response(endpoint, 200, payload)
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pat: &str) {
    let err = res.expect_err(&format!("expected error matching {pat}"));
    assert!(err.matches(pat), "expected {pat}, got {err}");
}

async fn run_course_classes_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("course_classes", move |db| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let admin = random_uuid();
        let client = random_uuid();
        let learner = random_uuid();
        let stranger = random_uuid();
        let org_a = random_uuid();
        let org_b = random_uuid();
        let template_a = random_uuid();
        let template_b = random_uuid();
        let run_a = random_uuid();
        let run_b = random_uuid();
        let run_c = random_uuid();
        let link = random_uuid();
        let request = random_uuid();

        let now = now_ms();
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition.to_owned(),
            release_commit: "ab".repeat(20),
            issued_at: date_offset(now, -6)?,
            starts_at: date_offset(now, -5)?,
            expires_at: date_offset(now, 4)?,
            grace_until: date_offset(now, 6)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 20,
                storage_bytes: 2_000_000,
                api_requests_per_minute: 60,
            },
        };
        let key = AcademyKeyPair::generate()?;
        if edition != "internal" {
            let envelope = sign_academy_licence(&terms, &key.signing_key)?;
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope,
                    public_key: key.verifying_key,
                    expected: AcademyExpected::from(&terms),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
            db.sql(&format!(
                "select private.configure_academy_course_access({}, {}, true)",
                q(&installation),
                q(&terms.release_commit),
            ))
            .await?;
        }

        let user_values = [&admin, &client, &learner, &stranger]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at) values
        {user_values};
      insert into public.user_roles(user_id,role) values
        ({},'admin'), ({},'client'), ({},'participant'), ({},'client');
      insert into public.organisations(id,name) values ({},'Sample school'), ({},'Other school');
      insert into public.client_organisation_memberships(user_id,organisation_id) values
        ({},{}), ({},{});
      insert into public.course_templates(id,title) values
        ({},'Semester I'), ({},'Semester II');
      insert into public.course_runs(id,template_id,organisation_id) values
        ({},{},{}), ({},{},{}), ({},{},{});
      insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day' from public.profiles where id={};
      insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values({},{},'active',{},{},now());
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values({},{},'enrolled',{});
    ",
            q(&admin),
            q(&client),
            q(&learner),
            q(&stranger),
            q(&org_a),
            q(&org_b),
            q(&client),
            q(&org_a),
            q(&stranger),
            q(&org_b),
            q(&template_a),
            q(&template_b),
            q(&run_a),
            q(&template_a),
            q(&org_a),
            q(&run_b),
            q(&template_b),
            q(&org_a),
            q(&run_c),
            q(&template_a),
            q(&org_b),
            q(&link),
            q(&org_a),
            q(&admin),
            q(&request),
            q(&learner),
            q(&org_a),
            q(&learner),
            q(&link),
            q(&admin),
            q(&run_a),
            q(&learner),
            q(&admin),
        ))
        .await?;

        if edition == "internal" {
            db.sql(&format!(
                "insert into private.company_premium_settings(organisation_id,enabled) values({},true),({},true)\n        on conflict(organisation_id) do update set enabled=true",
                q(&org_a),
                q(&org_b),
            ))
            .await?;
        }

        let rpc = |who: &str, name: &str, args: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "set local request.method='POST'; set local request.path={};\n        select public.require_portal_access(); select public.{name}({args});",
                q(&format!("/rpc/{name}")),
            );
            async move { db.actor_json(&who, &stmt).await }
        };

        let read = |who: &str, course: &str| {
            let fut = rpc(who, "course_class_options", &q(course));
            let edition = edition.to_owned();
            async move {
                let val = fut.await?;
                validate_rpc_result(&edition, "course_class_options", &val)?;
                Ok::<Value, QaError>(val)
            }
        };

        let save = |who: &str,
                    course: &str,
                    selected: Option<&str>,
                    name: Option<&str>,
                    version: i64| {
            let args = [
                q(course),
                selected.map_or_else(|| "null".to_owned(), q),
                name.map_or_else(|| "null".to_owned(), q),
                version.to_string(),
            ]
            .join(",");
            let fut = rpc(who, "set_course_class", &args);
            let edition = edition.to_owned();
            async move {
                let val = fut.await?;
                validate_rpc_result(&edition, "set_course_class", &val)?;
                Ok::<Value, QaError>(val)
            }
        };

        assert_eq!(read(&client, &run_a).await?["can_edit"], json!(true));
        assert_eq!(read(&admin, &run_a).await?["current"], Value::Null);
        assert_err_matches(read(&stranger, &run_a).await, "42501");
        assert_err_matches(
            save(&learner, &run_a, None, Some("Not allowed"), 0).await,
            "42501",
        );

        let created = save(&client, &run_a, None, Some("  Foundation group  "), 0).await?["current"]
            .clone();
        assert_eq!(created["name"], json!("Foundation group"));
        let created_id = created["id"]
            .as_str()
            .ok_or_else(|| QaError::new("expected created.id"))?;

        assert_eq!(
            save(&admin, &run_a, None, Some("foundation group"), 0).await?["version"],
            json!(1)
        );
        let grouped = save(&client, &run_b, Some(created_id), None, 0).await?;
        assert_eq!(
            grouped["courses"],
            json!([
                { "id": run_a, "title": "Semester I" },
                { "id": run_b, "title": "Semester II" },
            ])
        );
        assert_err_matches(save(&stranger, &run_c, Some(created_id), None, 0).await, "42501");
        assert_err_matches(
            save(&admin, &run_a, None, Some("Stale reassignment"), 0).await,
            "PT409",
        );
        assert_err_matches(
            db.sql(&format!(
                "\n      insert into private.course_class_assignments(course_id,organisation_id,class_id,version)\n      values({},{},{},1)",
                q(&run_c),
                q(&org_b),
                q(created_id),
            ))
            .await,
            "23503",
        );

        let learner_view = read(&learner, &run_a).await?;
        assert_eq!(learner_view["current"]["name"], json!("Foundation group"));
        assert_eq!(learner_view["courses"], json!([]));
        assert_eq!(learner_view["classes"], json!([]));
        assert_err_matches(read(&learner, &run_b).await, "42501");
        assert_eq!(
            db.sql("select count(*) from public.course_enrolments").await?,
            "1"
        );
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action = 'course.class.changed'")
                .await?,
            "2"
        );

        let (r1, r2) = tokio::join!(
            save(&admin, &run_a, None, Some("New group 1"), 1),
            save(&client, &run_a, None, Some("New group 2"), 1),
        );
        let missed = [r1, r2];
        assert_eq!(missed.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            missed
                .iter()
                .filter(|r| matches!(r, Err(err) if err.matches("PT409")))
                .count(),
            1
        );

        let cleared = save(&admin, &run_b, None, None, 1).await?;
        assert_eq!(cleared["version"], json!(2));
        assert_eq!(cleared["current"], Value::Null);
        assert_err_matches(
            db.actor(&admin, "select * from private.course_classes").await,
            "42501",
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            q(&client),
        ))
        .await?;
        assert_err_matches(read(&client, &run_a).await, "42501");

        if edition == "internal" {
            db.sql(&format!(
                "update private.company_premium_settings set enabled=false where organisation_id={}",
                q(&org_a),
            ))
            .await?;
            let standard = read(&admin, &run_a).await?;
            assert_eq!(standard["can_edit"], json!(true));
            let standard_name = standard["current"]["name"]
                .as_str()
                .ok_or_else(|| QaError::new("expected standard.current.name"))?;
            assert!(
                standard_name == "New group 1" || standard_name == "New group 2",
                "unexpected standard.current.name: {standard_name}"
            );
            assert_err_matches(read(&client, &run_a).await, "42501");
            let standard_version = standard["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("expected standard.version"))?;
            let revised =
                save(&admin, &run_a, None, Some("Standard class"), standard_version).await?;
            assert_eq!(revised["version"], json!(standard_version + 1));
            assert_eq!(revised["current"]["name"], json!("Standard class"));
        } else {
            db.sql(&format!(
                "update private.installation_verified_licence set expires_at=now()-interval '1 hour'\n        where installation_id={}",
                q(&installation),
            ))
            .await?;
            assert_eq!(read(&admin, &run_a).await?["can_edit"], json!(false));
            assert_err_matches(
                save(&admin, &run_a, None, Some("Grace write"), 2).await,
                "42501",
            );
            assert_err_matches(
                db.actor(
                    &admin,
                    &format!("select public.set_course_class({},null,'Direct write',2)", q(&run_a)),
                )
                .await,
                "42501",
            );
            db.sql(&format!(
                "select private.configure_academy_course_access({}, {}, false)",
                q(&installation),
                q(&terms.release_commit),
            ))
            .await?;
            assert_err_matches(read(&admin, &run_a).await, "42501");
        }

        println!(
            "PASS {edition}: private class scope, multiple courses, stale writes, audit, no implicit enrolments, and current entitlements"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_course_classes_internal() {
    if !qa::require_portal_test_mode("db_course_classes_internal") {
        return;
    }
    run_course_classes_edition("internal")
        .await
        .expect("db_course_classes_internal failed");
}

#[tokio::test]
async fn db_course_classes_customer_self_hosted() {
    if !qa::require_portal_test_mode("db_course_classes_customer_self_hosted") {
        return;
    }
    run_course_classes_edition("customer-self-hosted")
        .await
        .expect("db_course_classes_customer_self_hosted failed");
}

#[tokio::test]
async fn db_course_classes_customer_managed() {
    if !qa::require_portal_test_mode("db_course_classes_customer_managed") {
        return;
    }
    run_course_classes_edition("customer-managed")
        .await
        .expect("db_course_classes_customer_managed failed");
}
