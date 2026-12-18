//! Ported from `scripts/academy-course-publication-db-tests.mjs`.
//! Verify confirmed publication and write serialization in both dedicated LMS editions.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    endpoint: &str,
    args: &str,
    method: &str,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "set local request.path={}; set local request.method={};
       select public.require_portal_access(); select public.{endpoint}({args});",
            q(&format!("/rpc/{endpoint}")),
            q(method),
        ),
    )
    .await
}

fn checked(endpoint: &str, raw: &str) -> Result<Value, QaError> {
    let val: Value = serde_json::from_str(raw)?;
    ContractValidator::academy().validate_rpc_response(endpoint, 200, &val)?;
    Ok(val)
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_publication", move |db| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let first = random_uuid();
        let second = random_uuid();
        let foreign = random_uuid();
        let org = random_uuid();
        let template = random_uuid();

        let accounts = [
            (&manager, "admin"),
            (&teacher, "lecturer"),
            (&first, "participant"),
            (&second, "participant"),
            (&foreign, "participant"),
        ];

        let keys = AcademyKeyPair::generate()?;
        let now = now_ms();
        let time = |days: i64| format_utc_millis(now + days * 86_400_000);
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition.to_owned(),
            release_commit: "ab".repeat(20),
            issued_at: time(-7)?,
            starts_at: time(-6)?,
            expires_at: time(3)?,
            grace_until: time(4)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 20,
                storage_bytes: 2_000_000,
                api_requests_per_minute: 60,
            },
        };

        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: sign_academy_licence(&terms, &keys.signing_key)?,
                public_key: keys.verifying_key,
                expected: AcademyExpected::from(&terms),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: None,
            },
        )
        .await?;

        let configure = |active: bool| {
            let db = db.clone();
            let installation = installation.clone();
            let release_commit = terms.release_commit.clone();
            async move {
                db.sql(&format!(
                    "select private.configure_academy_course_access({},{},{active})",
                    q(&installation),
                    q(&release_commit),
                ))
                .await
            }
        };
        configure(true).await?;

        let user_values = accounts
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = accounts
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      {user_values};
      insert into public.user_roles(user_id,role) values {role_values};
      insert into public.organisations(id,name) values({},'Fictional Academy');
      insert into public.course_templates(id,title) values({},'Fictional workshop');",
            q(&org),
            q(&template),
        ))
        .await?;

        for learner in [&first, &second] {
            let link = random_uuid();
            db.sql(&format!(
                "insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day' from public.profiles where id={};
        insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values({},{},'active',{},{},now());",
                q(&link),
                q(&org),
                q(&manager),
                q(&random_uuid()),
                q(learner),
                q(&org),
                q(learner),
                q(&link),
                q(&manager),
            ))
            .await?;
        }

        let draft_payload = json!({
            "time_zone": "Australia/Brisbane",
            "delivery_type": "online",
            "venue": "",
            "sessions": [{ "starts_at": time(1)?, "ends_at": time(2)? }],
        });
        let draft_raw = rpc(
            &db,
            &manager,
            "academy_create_course_draft",
            &format!(
                "{},{},{},null,{}",
                q(&random_uuid()),
                q(&org),
                q(&template),
                q(&draft_payload.to_string()),
            ),
            "POST",
        )
        .await?;
        let draft_json: Value = serde_json::from_str(&draft_raw)?;
        let course = draft_json["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("course_run_id missing"))?
            .to_owned();

        let state = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.clone();
            async move {
                let raw = rpc(&db, &who, "academy_course_publication", &q(&course), "POST").await?;
                checked("academy_course_publication", &raw)
            }
        };
        let publish = |who: &str, capacity: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.clone();
            async move {
                let raw = rpc(
                    &db,
                    &who,
                    "academy_publish_course",
                    &format!("{},{capacity}", q(&course)),
                    "POST",
                )
                .await?;
                checked("academy_publish_course", &raw)
            }
        };
        let enrol = |learner: &str, status: &str| {
            let db = db.clone();
            let manager = manager.clone();
            let course = course.clone();
            let learner = learner.to_owned();
            let status = status.to_owned();
            async move {
                rpc(
                    &db,
                    &manager,
                    "manage_course_enrolment",
                    &format!("{},{},{}", q(&course), q(&learner), q(&status)),
                    "POST",
                )
                .await
            }
        };
        let open = |learner: &str| {
            let db = db.clone();
            let learner = learner.to_owned();
            let course = course.clone();
            async move {
                let raw = rpc(&db, &learner, "course_workspace", &q(&course), "POST").await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        assert_eq!(
            state(&manager).await?,
            json!({ "published": false, "capacity": null })
        );
        assert_err_matches(state(&first).await, "42501");
        assert_err_matches(publish(&first, 1).await, "42501");
        assert_err_matches(publish(&teacher, 1).await, "42501");
        assert_err_matches(publish(&manager, 0).await, "22023");
        assert_err_matches(publish(&manager, 1).await, "PT409");
        assert_err_matches(enrol(&first, "enrolled").await, "PT409");
        assert_err_matches(open(&first).await, "42501");

        rpc(
            &db,
            &manager,
            "academy_assign_course_instructor",
            &format!("{},{},{}", q(&course), q(&teacher), q(&random_uuid())),
            "POST",
        )
        .await?;
        assert_err_matches(
            rpc(
                &db,
                &manager,
                "academy_publish_course",
                &format!("{},1", q(&course)),
                "GET",
            )
            .await,
            "42501",
        );

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&teacher)
        ))
        .await?;
        assert_err_matches(publish(&manager, 1).await, "PT409");
        db.sql(&format!(
            "update public.profiles set active=true where id={}",
            q(&teacher)
        ))
        .await?;

        let published = json!({ "published": true, "capacity": 1 });
        let (p1, p2) = tokio::join!(publish(&manager, 1), publish(&manager, 1));
        assert_eq!([p1?, p2?], [published.clone(), published.clone()]);
        assert_err_matches(publish(&manager, 2).await, "PT409");
        assert_eq!(state(&manager).await?, published);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where action='academy.course.published' and resource_id={}",
                q(&course)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where course_run_id={} and status='published'",
                q(&course)
            ))
            .await?,
            "0"
        );
        assert_err_matches(enrol(&foreign, "enrolled").await, "42501");

        let (e_first, e_second) =
            tokio::join!(enrol(&first, "enrolled"), enrol(&second, "enrolled"));
        let (winner, waiting) = match (e_first, e_second) {
            (Ok(_), Err(err)) => {
                assert!(err.matches("PT409"), "expected PT409, got {err}");
                (first.as_str(), second.as_str())
            }
            (Err(err), Ok(_)) => {
                assert!(err.matches("PT409"), "expected PT409, got {err}");
                (second.as_str(), first.as_str())
            }
            (Ok(_), Ok(_)) => panic!("expected one concurrent enrolment to fail with PT409"),
            (Err(e1), Err(e2)) => {
                panic!("expected one concurrent enrolment to succeed: {e1}; {e2}")
            }
        };

        assert_eq!(open(winner).await?["access"]["learner"], true);
        assert_err_matches(open(waiting).await, "42501");
        enrol(winner, "enrolled").await?;
        enrol(winner, "removed").await?;
        enrol(waiting, "enrolled").await?;
        assert_err_matches(open(winner).await, "42501");
        assert_eq!(open(waiting).await?["access"]["learner"], true);

        let resize = |who: &str, expected: i64, capacity: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.clone();
            async move {
                let raw = rpc(
                    &db,
                    &who,
                    "academy_set_course_capacity",
                    &format!("{},{expected},{capacity}", q(&course)),
                    "POST",
                )
                .await?;
                checked("academy_set_course_capacity", &raw)
            }
        };

        assert_err_matches(resize(&teacher, 1, 2).await, "42501");
        assert_eq!(
            resize(&manager, 1, 2).await?,
            json!({ "published": true, "capacity": 2 })
        );
        assert_eq!(
            resize(&manager, 1, 2).await?,
            json!({ "published": true, "capacity": 2 })
        );
        assert_err_matches(resize(&manager, 1, 3).await, "PT409");
        enrol(winner, "enrolled").await?;
        assert_err_matches(resize(&manager, 2, 1).await, "PT409");
        enrol(winner, "removed").await?;
        assert_eq!(resize(&manager, 2, 1).await?, published);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where action='academy.course.capacity_updated' and resource_id={}",
                q(&course)
            ))
            .await?,
            "2"
        );

        let mut expired_terms = terms.clone();
        expired_terms.issued_at = time(-5)?;
        expired_terms.starts_at = time(-4)?;
        expired_terms.expires_at = time(-1)?;
        db.sql(&format!(
            "select private.apply_verified_installation_licence({})",
            q(&serde_json::to_string(&expired_terms)?),
        ))
        .await?;
        assert_eq!(state(&manager).await?, published);
        assert_err_matches(publish(&manager, 1).await, "42501");
        assert_err_matches(resize(&manager, 1, 2).await, "42501");
        assert_err_matches(enrol(waiting, "removed").await, "42501");

        configure(false).await?;
        assert_err_matches(state(&manager).await, "42501");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_enrolments where course_run_id={}",
                q(&course)
            ))
            .await?,
            "2"
        );

        println!(
            "PASS {edition}: scoped publication, current teacher, idempotency, concurrent capacity, learner access and retention"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_publication() {
    if !qa::require_portal_test_mode("db_academy_course_publication") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        run_edition(edition).await.unwrap_or_else(|err| {
            panic!("db_academy_course_publication ({edition}) failed: {err}")
        });
    }
}
