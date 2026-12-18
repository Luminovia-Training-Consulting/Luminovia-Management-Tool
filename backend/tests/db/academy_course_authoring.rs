//! Ported from `scripts/academy-course-authoring-db-tests.mjs`.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn assert_rejects_any<T: std::fmt::Debug>(res: Result<T, QaError>, patterns: &[&str]) {
    let err = res.expect_err(&format!("expected failure matching one of {patterns:?}"));
    assert!(
        patterns.iter().any(|p| err.matches(p)),
        "expected error matching one of {patterns:?}, got: {err}"
    );
}

async fn gate(db: &TestDatabase, user: &str, path: &str, method: &str) -> Result<String, QaError> {
    db.actor(
        user,
        &format!(
            "set local request.path={};
         set local request.method={};
         set local request.headers='{{\"accept-profile\":\"public\",\"content-profile\":\"public\"}}';
         select public.require_portal_access()",
            q(path),
            q(method),
        ),
    )
    .await
}

async fn catalogue(
    db: &TestDatabase,
    who: &str,
    destination: &str,
    with_gate: bool,
) -> Result<Value, QaError> {
    let prefix = if with_gate {
        "set local request.path='/rpc/course_curriculum_catalogue';set local request.method='GET';select public.require_portal_access();"
    } else {
        ""
    };
    db.actor_json(
        who,
        &format!(
            "{prefix}select public.course_curriculum_catalogue({})",
            q(destination),
        ),
    )
    .await
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_course_authoring", move |db| async move {
        let edition = edition_owned.as_str();
        let user = random_uuid();
        let manager = random_uuid();
        let installation_id = random_uuid();
        let now = now_ms();
        let date = |days: i64| format_utc_millis(now + days * 86_400_000);
        let terms = AcademyTerms {
            installation_id: installation_id.clone(),
            edition: edition.to_owned(),
            release_commit: "cd".repeat(20),
            issued_at: date(-2)?,
            starts_at: date(-1)?,
            expires_at: date(2)?,
            grace_until: date(5)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 10,
                storage_bytes: 10_000_000,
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
                envelope,
                public_key: key.verifying_key,
                expected,
                now_ms: Some(now),
                enabled: true,
                release_pdf_brand: None,
            },
        )
        .await?;

        let org = random_uuid();
        let template = random_uuid();
        let source = random_uuid();
        let destination = random_uuid();
        let module = random_uuid();
        let lesson = random_uuid();
        let reactivation_run = random_uuid();
        let reactivation_user = random_uuid();

        let published = json!({
            "modules": [
                {
                    "id": module,
                    "title": "Fictional module",
                    "description": "",
                    "lessons": [
                        {
                            "id": lesson,
                            "title": "Fictional lesson",
                            "objectives": "",
                            "duration_minutes": 10,
                            "body": { "type": "doc", "content": [{ "type": "paragraph" }] },
                        },
                    ],
                },
            ],
        });
        let published_json = published.to_string();

        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at)
      values ({user},{user_email},now()), ({manager},{manager_email},now()),
        ({reactivation_user},{reactivation_email},now());
      insert into public.user_roles(user_id,role) values ({user},'participant'), ({manager},'admin'),
        ({reactivation_user},'participant');
      insert into public.organisations(id,name) values ({org},'Fictional Academy');
      insert into public.course_templates(id,title) values ({template},'Fictional curriculum');
      insert into public.course_runs(id,template_id,organisation_id,published) values
        ({source},{template},{org},true), ({destination},{template},{org},true),
        ({reactivation_run},{template},{org},true);
      insert into private.course_content_revisions(course_run_id,version,content,published_by)
        values ({source},1,{published},{manager});
    ",
            user = q(&user),
            user_email = q(&format!("{user}@example.invalid")),
            manager = q(&manager),
            manager_email = q(&format!("{manager}@example.invalid")),
            reactivation_user = q(&reactivation_user),
            reactivation_email = q(&format!("{reactivation_user}@example.invalid")),
            org = q(&org),
            template = q(&template),
            source = q(&source),
            destination = q(&destination),
            reactivation_run = q(&reactivation_run),
            published = q(&published_json),
        ))
        .await?;

        // An enrolment completed before the first publication has no pinned
        // version. Reactivating it later must bind it to the current publication.
        db.sql(&format!(
            "insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values ({},{},'completed',{});",
            q(&reactivation_run),
            q(&reactivation_user),
            q(&manager),
        ))
        .await?;
        let before_reactivation = db
            .sql_json(&format!(
                "select json_build_object(
      'course_content_version', course_content_version)
      from public.course_enrolments where course_run_id={} and user_id={};",
                q(&reactivation_run),
                q(&reactivation_user),
            ))
            .await?;
        assert_eq!(before_reactivation["course_content_version"], Value::Null);

        db.sql(&format!(
            "insert into private.course_content_revisions(course_run_id,version,content,published_by)
      values ({run},1,{published},{manager});
      update public.course_enrolments set status='enrolled'
      where course_run_id={run} and user_id={user};",
            run = q(&reactivation_run),
            published = q(&published_json),
            manager = q(&manager),
            user = q(&reactivation_user),
        ))
        .await?;
        let after_reactivation = db
            .sql_json(&format!(
                "select json_build_object(
      'course_content_version', course_content_version)
      from public.course_enrolments where course_run_id={} and user_id={};",
                q(&reactivation_run),
                q(&reactivation_user),
            ))
            .await?;
        assert_eq!(after_reactivation["course_content_version"], 1);

        gate(&db, &user, "/rpc/course_content_studio", "GET").await?;
        gate(&db, &user, "/rpc/course_content_studio", "POST").await?;
        gate(&db, &user, "/rpc/course_curriculum_catalogue", "GET").await?;
        let current_catalogue = catalogue(&db, &manager, &destination, true).await?;
        assert_eq!(current_catalogue["items"][0]["lesson_id"], lesson);
        assert_rejects(catalogue(&db, &user, &destination, true).await, "42501");
        gate(&db, &user, "/rpc/course_content_action", "POST").await?;
        assert_rejects_any(
            gate(&db, &user, "/rpc/course_content_action", "GET").await,
            &["42501", "Academy course operation unavailable"],
        );

        db.sql(&format!(
            "update private.installation_verified_licence
      set expires_at=now()-interval '1 second'
      where installation_id={};",
            q(&installation_id),
        ))
        .await?;
        gate(&db, &user, "/rpc/course_content_studio", "GET").await?;
        gate(&db, &user, "/rpc/course_content_studio", "POST").await?;
        gate(&db, &user, "/rpc/course_curriculum_catalogue", "GET").await?;
        assert_eq!(
            catalogue(&db, &manager, &destination, true).await?,
            current_catalogue
        );
        assert_rejects_any(
            gate(&db, &user, "/rpc/course_content_action", "POST").await,
            &["42501", "Academy course operation unavailable"],
        );

        db.sql(&format!(
            "update private.installation_verified_licence
      set grace_until=now()-interval '1 second'
      where installation_id={};",
            q(&installation_id),
        ))
        .await?;
        assert_rejects_any(
            gate(&db, &user, "/rpc/course_content_studio", "GET").await,
            &["42501", "Academy course operation unavailable"],
        );
        assert_rejects_any(
            gate(&db, &user, "/rpc/course_curriculum_catalogue", "GET").await,
            &["42501", "Academy course operation unavailable"],
        );
        assert_rejects(catalogue(&db, &manager, &destination, false).await, "42501");

        println!(
            "PASS {edition} course-content gateway active, grace and expiry boundaries"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_authoring() {
    if !qa::require_portal_test_mode("db_academy_course_authoring") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        run_edition(edition)
            .await
            .unwrap_or_else(|err| panic!("db_academy_course_authoring ({edition}) failed: {err}"));
    }
}
