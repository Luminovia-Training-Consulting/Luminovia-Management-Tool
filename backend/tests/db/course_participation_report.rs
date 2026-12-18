//! Ported from `scripts/course-participation-report-db-tests.mjs`.
//! Confirms role, licence, history and paging boundaries for the real report RPC.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::{ContractValidator, assert_zod_schema};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn date_offset(epoch_ms: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(epoch_ms + delta_ms)
}

async fn call_report(
    db: &TestDatabase,
    who: &str,
    target: &str,
    after: Option<&str>,
    limit: i64,
) -> Result<Value, QaError> {
    let after_sql = match after {
        Some(a) => q(a),
        None => "null".to_owned(),
    };
    let value = db
        .actor(
            who,
            &format!(
                "set local request.path='/rpc/academy_course_participation_report';\n          set local request.method='POST';\n          select public.require_portal_access();\n          select public.academy_course_participation_report({},{after_sql},{limit})",
                q(target),
            ),
        )
        .await?;
    let payload: Value = serde_json::from_str(&value)?;
    ContractValidator::academy().validate_path_response(
        "/rest/v1/rpc/academy_course_participation_report",
        "post",
        200,
        &payload,
    )?;
    assert_zod_schema("courseParticipationReportSchema", &payload)?;
    Ok(payload)
}

fn sorted_user_ids(report: &Value) -> Result<Vec<String>, QaError> {
    let rows = report["rows"]
        .as_array()
        .ok_or_else(|| QaError::new("expected rows array"))?;
    let mut ids: Vec<String> = rows
        .iter()
        .map(|row| {
            row["user_id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("missing user_id in row"))
        })
        .collect::<Result<_, _>>()?;
    ids.sort();
    Ok(ids)
}

fn row_user_ids(report: &Value) -> Result<Vec<String>, QaError> {
    let rows = report["rows"]
        .as_array()
        .ok_or_else(|| QaError::new("expected rows array"))?;
    rows.iter()
        .map(|row| {
            row["user_id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("missing user_id in row"))
        })
        .collect()
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_course_participation_report", move |db| async move {
        let edition = edition_owned.as_str();
        let admin = random_uuid();
        let company = random_uuid();
        let foreign = random_uuid();
        let learner = random_uuid();
        let second = random_uuid();
        let removed = random_uuid();
        let instructor = random_uuid();
        let remote = random_uuid();

        let org = random_uuid();
        let other = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let unrelated = random_uuid();
        let first = random_uuid();
        let last = random_uuid();
        let outside = random_uuid();

        let roles = [
            (&admin, "admin"),
            (&company, "client"),
            (&foreign, "client"),
            (&learner, "participant"),
            (&second, "participant"),
            (&removed, "participant"),
            (&instructor, "lecturer"),
            (&remote, "participant"),
        ];
        let participant_links = [
            (random_uuid(), random_uuid(), &learner, &org),
            (random_uuid(), random_uuid(), &second, &org),
            (random_uuid(), random_uuid(), &remote, &other),
        ];

        let epoch = now_ms();
        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "d2".repeat(20),
            issued_at: date_offset(epoch, -5.0)?,
            starts_at: date_offset(epoch, -4.0)?,
            expires_at: date_offset(epoch, 15.0)?,
            grace_until: date_offset(epoch, 30.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 25,
                storage_bytes: 1_000_000,
                api_requests_per_minute: 100,
            },
        };

        if edition != "internal" {
            let key = AcademyKeyPair::generate()?;
            let envelope = sign_academy_licence(&terms, &key.signing_key)?;
            let expected = AcademyExpected::from(&terms);
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: envelope.clone(),
                    public_key: key.verifying_key,
                    expected: expected.clone(),
                    now_ms: Some(epoch),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
            configure_academy_course_access(
                &db,
                &AcademyCourseAccessOptions {
                    envelope,
                    public_key: key.verifying_key,
                    expected,
                    now_ms: Some(epoch),
                    enabled: true,
                    release_pdf_brand: None,
                },
            )
            .await?;
        }

        let users_values = roles
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let link_request_values = participant_links
            .iter()
            .map(|(id, request_id, user, organisation)| {
                format!(
                    "({},{},{},{},\n              (select luminovia_user_id from public.profiles where id={}),\n              {},'accepted',now()+interval '1 day')",
                    q(id),
                    q(organisation),
                    q(&admin),
                    q(request_id),
                    q(user),
                    q(user),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let link_membership_values = participant_links
            .iter()
            .map(|(id, _, user, organisation)| {
                format!(
                    "({},{},'active',{},{},now())",
                    q(organisation),
                    q(user),
                    q(id),
                    q(&admin),
                )
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at) values
        {users_values};
      insert into public.user_roles(user_id,role) values
        {roles_values};
      update public.profiles set display_name='Fictional report learner' where id={learner_q};
      insert into public.organisations(id,name)
        values ({org_q},'Fictional reporting academy'),({other_q},'Unrelated academy');
      insert into public.client_organisation_memberships(user_id,organisation_id)
        values ({company_q},{org_q}),({foreign_q},{other_q});
      insert into private.company_participant_link_requests(
        id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
      ) values {link_request_values};
      insert into private.company_participant_memberships(
        organisation_id,user_id,status,link_request_id,invited_by,joined_at
      ) values {link_membership_values};
      insert into public.course_templates(id,title) values ({template_q},'Fictional course');
      insert into public.course_runs(id,template_id,organisation_id,time_zone)
        values ({run_q},{template_q},{org_q},'Europe/Berlin'),
               ({unrelated_q},{template_q},{other_q},'UTC');
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
        values ({first_q},{run_q},now()-interval '4 hours',now()-interval '3 hours'),
               ({last_q},{run_q},now()-interval '2 hours',now()-interval '1 hour'),
               ({outside_q},{unrelated_q},now()-interval '2 hours',now()-interval '1 hour');
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values ({run_q},{learner_q},'completed',{admin_q}),
               ({run_q},{second_q},'enrolled',{admin_q}),
               ({run_q},{remote_q},'completed',{admin_q}),
               ({run_q},{removed_q},'removed',{admin_q}),
               ({unrelated_q},{learner_q},'completed',{admin_q});
      insert into private.course_attendance(session_id,user_id,state,register_status,staff_note)
        values ({first_q},{learner_q},'attended',null,'Private arrival note'),
               ({last_q},{learner_q},'absent','excused','Private excuse'),
               ({outside_q},{learner_q},'absent','absent','Other course'),
               ({first_q},{second_q},'reported',null,'Unverified presence');
      insert into private.course_completion_records(run_id,user_id,snapshot,revoked_at)
        values ({run_q},{learner_q},'{{\"private\":\"completion snapshot\"}}',null),
               ({run_q},{second_q},'{{}}',now());
    ",
            learner_q = q(&learner),
            org_q = q(&org),
            other_q = q(&other),
            company_q = q(&company),
            foreign_q = q(&foreign),
            template_q = q(&template),
            run_q = q(&run),
            unrelated_q = q(&unrelated),
            first_q = q(&first),
            last_q = q(&last),
            outside_q = q(&outside),
            admin_q = q(&admin),
            second_q = q(&second),
            remote_q = q(&remote),
            removed_q = q(&removed),
        ))
        .await?;

        if edition == "internal" {
            db.actor(
                &admin,
                &format!(
                    "select public.set_company_premium({},true,0,{})",
                    q(&org),
                    q(&random_uuid()),
                ),
            )
            .await?;
            let err = call_report(&db, &admin, &run, None, 100)
                .await
                .expect_err("expected 42501 for internal edition");
            assert!(err.matches("42501"), "{err}");
            println!(
                "PASS internal Premium does not use the dedicated participation report API"
            );
            return Ok(());
        }

        let full = call_report(&db, &admin, &run, None, 100).await?;
        assert_eq!(full["course_id"], run);
        assert_eq!(full["session_count"], 2);

        let company_report = call_report(&db, &company, &run, None, 100).await?;
        let mut expected_company_ids = vec![learner.clone(), second.clone()];
        expected_company_ids.sort();
        assert_eq!(sorted_user_ids(&company_report)?, expected_company_ids);

        let mut expected_full_ids = vec![learner.clone(), second.clone(), remote.clone()];
        expected_full_ids.sort();
        assert_eq!(sorted_user_ids(&full)?, expected_full_ids);

        let full_rows = full["rows"]
            .as_array()
            .ok_or_else(|| QaError::new("expected rows array in full"))?;
        let learner_row = full_rows
            .iter()
            .find(|r| r["user_id"] == learner)
            .ok_or_else(|| QaError::new("missing learner row"))?;
        let participant_id = db
            .sql(&format!(
                "select luminovia_user_id from public.profiles where id={}",
                q(&learner)
            ))
            .await?;
        assert_eq!(
            *learner_row,
            json!({
                "user_id": learner,
                "participant_id": participant_id,
                "name": "Fictional report learner",
                "enrolment": "completed",
                "present": 1,
                "absent": 0,
                "excused": 1,
                "completion": "issued",
            })
        );

        let second_row = full_rows
            .iter()
            .find(|r| r["user_id"] == second)
            .ok_or_else(|| QaError::new("missing second row"))?;
        assert_eq!(second_row["completion"], "revoked");
        assert_eq!(second_row["present"], 0);

        let first_page = call_report(&db, &company, &run, None, 1).await?;
        assert_eq!(first_page["next_after"], first_page["rows"][0]["user_id"]);
        let next_after = first_page["next_after"]
            .as_str()
            .ok_or_else(|| QaError::new("missing next_after"))?
            .to_owned();
        let second_page = call_report(&db, &company, &run, Some(&next_after), 1).await?;

        let mut combined = first_page["rows"]
            .as_array()
            .ok_or_else(|| QaError::new("missing first_page rows"))?
            .clone();
        combined.extend(
            second_page["rows"]
                .as_array()
                .ok_or_else(|| QaError::new("missing second_page rows"))?
                .clone(),
        );
        assert_eq!(Value::Array(combined), company_report["rows"]);
        assert_eq!(second_page["next_after"], Value::Null);

        let second_last_id = second_page["rows"][0]["user_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing second_page row user_id"))?;
        assert_eq!(
            call_report(&db, &company, &run, Some(second_last_id), 100).await?["rows"],
            json!([])
        );

        db.sql(&format!(
            "update private.company_participant_memberships\n        set status='removed',removed_at=now()\n        where organisation_id={} and user_id={}",
            q(&org),
            q(&second),
        ))
        .await?;
        assert_eq!(
            row_user_ids(&call_report(&db, &company, &run, None, 100).await?)?,
            vec![learner.clone()]
        );
        assert_eq!(call_report(&db, &admin, &run, None, 100).await?, full);

        let err = call_report(&db, &admin, &run, None, 201)
            .await
            .expect_err("expected 22023 for limit 201");
        assert!(err.matches("22023"), "{err}");

        for who in [&learner, &foreign, &instructor] {
            let err = call_report(&db, who, &run, None, 100)
                .await
                .expect_err("expected 42501 for unauthorized caller");
            assert!(err.matches("42501"), "{err}");
        }
        let err = call_report(&db, &company, &unrelated, None, 100)
            .await
            .expect_err("expected 42501 for unrelated run");
        assert!(err.matches("42501"), "{err}");

        let assigned_course = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id,time_zone)\n        values({assigned},{template_q},{org_q},'UTC');\n        insert into public.course_sessions(course_run_id,starts_at,ends_at)\n        values({assigned},now()+interval '2 days',now()+interval '2 days 1 hour');",
            assigned = q(&assigned_course),
            template_q = q(&template),
            org_q = q(&org),
        ))
        .await?;
        let assignment = db
            .actor_json(
                &admin,
                &format!(
                    "select public.academy_assign_course_instructor({},{},{})",
                    q(&assigned_course),
                    q(&instructor),
                    q(&random_uuid()),
                ),
            )
            .await?;
        assert_eq!(assignment["status"], "confirmed");

        db.sql(&format!(
            "insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)\n        values ({assigned},{learner_q},'completed',{admin_q}),\n               ({assigned},{remote_q},'completed',{admin_q});",
            assigned = q(&assigned_course),
            learner_q = q(&learner),
            admin_q = q(&admin),
            remote_q = q(&remote),
        ))
        .await?;

        let instructor_report = call_report(&db, &instructor, &assigned_course, None, 100).await?;
        assert_eq!(row_user_ids(&instructor_report)?, vec![learner.clone()]);

        let mut expected_assigned_ids = vec![learner.clone(), remote.clone()];
        expected_assigned_ids.sort();
        assert_eq!(
            sorted_user_ids(&call_report(&db, &admin, &assigned_course, None, 100).await?)?,
            expected_assigned_ids
        );

        db.sql(&format!(
            "update private.company_participant_memberships\n        set status='removed',removed_at=now()\n        where organisation_id={} and user_id={}",
            q(&org),
            q(&learner),
        ))
        .await?;
        assert_eq!(
            call_report(&db, &instructor, &assigned_course, None, 100).await?["rows"],
            json!([])
        );

        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='lecturer'",
            q(&instructor),
        ))
        .await?;
        let err = call_report(&db, &instructor, &assigned_course, None, 100)
            .await
            .expect_err("expected 42501 after instructor role removed");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()\n      where user_id={} and organisation_id={}",
            q(&company),
            q(&org),
        ))
        .await?;
        let err = call_report(&db, &company, &run, Some(&next_after), 100)
            .await
            .expect_err("expected 42501 after company membership removed");
        assert!(err.matches("42501"), "{err}");

        let grace = AcademyTerms {
            issued_at: date_offset(epoch, -1.4)?,
            starts_at: date_offset(epoch, -1.3)?,
            expires_at: date_offset(epoch, -0.5)?,
            grace_until: date_offset(epoch, 3.0)?,
            ..terms.clone()
        };
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb)",
            q(&serde_json::to_string(&grace)?),
        ))
        .await?;
        assert_eq!(call_report(&db, &admin, &run, None, 100).await?, full);

        let expired = AcademyTerms {
            issued_at: date_offset(epoch, -1.2)?,
            starts_at: date_offset(epoch, -1.1)?,
            grace_until: date_offset(epoch, -0.1)?,
            ..grace
        };
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb)",
            q(&serde_json::to_string(&expired)?),
        ))
        .await?;
        let err = call_report(&db, &admin, &run, None, 100)
            .await
            .expect_err("expected 42501 after licence expired");
        assert!(err.matches("42501"), "{err}");

        println!(
            "PASS {edition} exact course participation, scoped identity, attendance, completion and cursor revocation"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_course_participation_report_internal() {
    if !qa::require_portal_test_mode("db_course_participation_report_internal") {
        return;
    }
    run_edition("internal")
        .await
        .expect("db_course_participation_report_internal failed");
}

#[tokio::test]
async fn db_course_participation_report_customer_managed() {
    if !qa::require_portal_test_mode("db_course_participation_report_customer_managed") {
        return;
    }
    run_edition("customer-managed")
        .await
        .expect("db_course_participation_report_customer_managed failed");
}

#[tokio::test]
async fn db_course_participation_report_customer_self_hosted() {
    if !qa::require_portal_test_mode("db_course_participation_report_customer_self_hosted") {
        return;
    }
    run_edition("customer-self-hosted")
        .await
        .expect("db_course_participation_report_customer_self_hosted failed");
}
