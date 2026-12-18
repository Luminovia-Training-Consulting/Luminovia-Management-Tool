//! Ported from `scripts/academy-course-peer-feedback-db-tests.mjs`.
//! Check private peer participation through both dedicated Academy licence gates.

use crate::qa::{
    self, QaError,
    academy::{
        AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
        PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
        prepare_academy_installation, sign_academy_licence,
    },
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};
use serde_json::{Value, json};
use std::sync::Arc;

fn gate(path: &str, method: &str) -> String {
    format!(
        "set local request.path={};
       set local request.method={};
       set local request.headers='{{\"accept-profile\":\"public\",\"content-profile\":\"public\"}}';
       select public.require_portal_access();",
        q(&format!("/rpc/{path}")),
        q(method),
    )
}

async fn worker(db: &TestDatabase, name: &str, args: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "begin;set local role service_role;{}select public.{name}({args});commit;",
        gate(name, "POST"),
    ))
    .await
}

async fn verify_upload(db: &TestDatabase, file: &Value, digest: &str) -> Result<(), QaError> {
    let doc_id = file["document_id"]
        .as_str()
        .ok_or_else(|| QaError::new("file missing document_id"))?;
    let ver_id = file["version_id"]
        .as_str()
        .ok_or_else(|| QaError::new("file missing version_id"))?;
    let target = format!("{},{}", q(doc_id), q(ver_id));
    let lease = worker(
        db,
        "learning_upload_scan",
        &format!("{target},'begin',null,{},null", q(digest)),
    )
    .await?;
    assert_eq!(
        worker(
            db,
            "learning_upload_scan",
            &format!(
                "{target},'clean',{},{},'Luminovia file format validation v1'",
                q(&lease),
                q(digest)
            ),
        )
        .await?,
        lease
    );
    assert_eq!(
        worker(
            db,
            "learning_upload_scan",
            &format!("{target},'end',{},null,null", q(&lease)),
        )
        .await?,
        lease
    );
    Ok(())
}

async fn storage_path(
    db: &TestDatabase,
    kind: &str,
    file: &Value,
    digest: &str,
    course: Option<&str>,
    round: Option<i64>,
) -> Result<String, QaError> {
    let ver_id = file["version_id"]
        .as_str()
        .ok_or_else(|| QaError::new("file missing version_id"))?;
    let course_sql = match course {
        Some(c) => q(c),
        None => "null".to_owned(),
    };
    let round_sql = match round {
        Some(r) => r.to_string(),
        None => "null".to_owned(),
    };
    worker(
        db,
        "learning_file_storage_path",
        &format!(
            "{},{},{},{course_sql},{round_sql}",
            q(kind),
            q(ver_id),
            q(digest)
        ),
    )
    .await
}

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err("expected query/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_peer_feedback", move |db: Arc<TestDatabase>| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let admin = random_uuid();
        let absent_teacher = random_uuid();
        let learner = random_uuid();
        let company = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let link_request = random_uuid();

        let now = now_ms();
        let date = |offset_days: i64| format_utc_millis(now + offset_days * 86_400_000);
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition.to_owned(),
            release_commit: "bb".repeat(20),
            issued_at: date(-3)?,
            starts_at: date(-2)?,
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

        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at) values
        ({},'manager@example.invalid',now()), ({},'lecturer@example.invalid',now()),
        ({},'participant@example.invalid',now());
      insert into public.user_roles(user_id,role) values
        ({},'admin'), ({},'lecturer'), ({},'participant');
      insert into public.organisations(id,name) values ({},'Fictional Academy');
      insert into public.course_templates(id,title) values ({},'Fictional Academy course');
      insert into public.course_runs(id,template_id,organisation_id,published)
        values ({},{},{},true);
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
        values ({},now()-interval '2 hours',now()-interval '1 hour');
      insert into private.company_participant_link_requests
        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day'
        from public.profiles where id={};
      insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values ({},{},'active',{},{},now());
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values ({},{},'enrolled',{});
    ",
            q(&admin),
            q(&absent_teacher),
            q(&learner),
            q(&admin),
            q(&absent_teacher),
            q(&learner),
            q(&company),
            q(&template),
            q(&run),
            q(&template),
            q(&company),
            q(&run),
            q(&link_request),
            q(&company),
            q(&admin),
            q(&random_uuid()),
            q(&learner),
            q(&company),
            q(&learner),
            q(&link_request),
            q(&admin),
            q(&run),
            q(&learner),
            q(&admin),
        ))
        .await?;

        let read = |who: &str, with_gate: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                let prefix = if with_gate {
                    gate("course_peer_feedback", "GET")
                } else {
                    String::new()
                };
                let raw = db
                    .actor(&who, &format!("{prefix}select public.course_peer_feedback({})", q(&run)))
                    .await?;
                Ok::<Value, QaError>(serde_json::from_str(raw.trim())?)
            }
        };
        let write = |who: &str, action: &str, payload: Value, with_gate: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let action = action.to_owned();
            async move {
                let prefix = if with_gate {
                    gate("course_peer_feedback_action", "POST")
                } else {
                    String::new()
                };
                db.actor(
                    &who,
                    &format!(
                        "{prefix}select public.course_peer_feedback_action({},{},{})",
                        q(&run),
                        q(&action),
                        q(&payload.to_string()),
                    ),
                )
                .await
            }
        };

        assert_rejects_with(read(&absent_teacher, true).await, "42501");
        assert_eq!(
            write(
                &admin,
                "open",
                json!({ "body": "Write an anonymised problem report." }),
                true
            )
            .await?
            .trim(),
            "t"
        );
        assert_eq!(
            write(
                &learner,
                "entry",
                json!({ "revision": 0, "body": "My fictional report" }),
                true
            )
            .await?
            .trim(),
            "t"
        );

        let attachment_digest = "b".repeat(64);
        let attachment: Value = serde_json::from_str(
            &db.actor(
                &learner,
                &format!(
                    "{}select public.reserve_learning_portfolio_evidence('private-filename.txt','text/plain',12,{},{})",
                    gate("reserve_learning_portfolio_evidence", "POST"),
                    q(&random_uuid()),
                    q(&attachment_digest),
                ),
            )
            .await?,
        )?;
        assert_eq!(
            storage_path(&db, "portfolio_evidence", &attachment, &attachment_digest, None, None)
                .await?,
            ""
        );
        verify_upload(&db, &attachment, &attachment_digest).await?;
        assert_eq!(
            storage_path(&db, "portfolio_evidence", &attachment, &attachment_digest, None, None)
                .await?,
            attachment["object_path"].as_str().unwrap_or_default()
        );
        assert_eq!(
            write(
                &learner,
                "entry",
                json!({
                    "revision": 1,
                    "body": "My fictional report",
                    "attachment_version": attachment["version_id"],
                }),
                true
            )
            .await?
            .trim(),
            "t"
        );

        let attachment_version = attachment["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("attachment missing version_id"))?
            .to_owned();
        let download = |who: &str, with_gate: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let ver = attachment_version.clone();
            async move {
                let prefix = if with_gate {
                    gate("course_peer_feedback_attachment", "GET")
                } else {
                    String::new()
                };
                let raw = db
                    .actor(
                        &who,
                        &format!(
                            "{prefix}select public.course_peer_feedback_attachment({},1,{})",
                            q(&run),
                            q(&ver),
                        ),
                    )
                    .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        let learner_entry = read(&learner, true).await?["own_entry"].clone();
        assert_eq!(learner_entry["body"], "My fictional report");
        assert_eq!(download(&learner, true).await?["name"], "peer-attachment.txt");
        assert_eq!(download(&admin, true).await?["sha256"], attachment_digest);
        assert_rejects_with(download(&absent_teacher, true).await, "42501");
        assert_eq!(
            storage_path(
                &db,
                "peer_feedback",
                &attachment,
                &attachment_digest,
                Some(&run),
                Some(1),
            )
            .await?,
            attachment["object_path"].as_str().unwrap_or_default()
        );
        assert_eq!(
            storage_path(
                &db,
                "peer_feedback",
                &attachment,
                &attachment_digest,
                Some(&run),
                Some(2),
            )
            .await?,
            ""
        );
        assert_rejects_with(
            db.sql(
                "begin;set local role service_role;
      set local request.path='/document_versions';set local request.method='GET';
      select public.require_portal_access();commit;",
            )
            .await,
            "42501",
        );
        assert_eq!(
            read(&admin, true).await?["entries"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(read(&learner, true).await?["entries"], json!([]));

        let sha = "a".repeat(64);
        let scorm_read = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                let raw = db
                    .actor(
                        &who,
                        &format!(
                            "{}select public.course_scorm_packages({})",
                            gate("course_scorm_packages", "GET"),
                            q(&run),
                        ),
                    )
                    .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let reservation: Value = serde_json::from_str(
            &db.actor(
                &admin,
                &format!(
                    "{}select public.reserve_course_scorm_package({},'example.zip',120,{},{})",
                    gate("reserve_course_scorm_package", "POST"),
                    q(&run),
                    q(&random_uuid()),
                    q(&sha),
                ),
            )
            .await?,
        )?;
        let reservation_ver = reservation["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("reservation missing version_id"))?
            .to_owned();
        let scorm_write = |who: &str, action: &str, payload: Value| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let ver = reservation_ver.clone();
            let action = action.to_owned();
            async move {
                db.actor(
                    &who,
                    &format!(
                        "{}select public.course_scorm_action({},{},{},{})",
                        gate("course_scorm_action", "POST"),
                        q(&run),
                        q(&ver),
                        q(&action),
                        q(&payload.to_string()),
                    ),
                )
                .await
            }
        };
        let scorm_download = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let ver = reservation_ver.clone();
            async move {
                let raw = db
                    .actor(
                        &who,
                        &format!(
                            "{}select public.course_scorm_download({},{})",
                            gate("course_scorm_download", "POST"),
                            q(&run),
                            q(&ver),
                        ),
                    )
                    .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let publish = json!({
            "title": "A fictional package",
            "sha256": sha,
            "lessons": [{ "id": "first", "title": "First lesson" }],
        });
        assert_eq!(
            scorm_read(&learner).await?["packages"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
        assert_rejects_with(scorm_write(&admin, "publish", publish.clone()).await, "42501");
        verify_upload(&db, &reservation, &sha).await?;
        assert_eq!(
            scorm_write(&admin, "publish", publish).await?.trim(),
            "t"
        );
        assert_eq!(
            storage_path(&db, "scorm_package", &reservation, &sha, Some(&run), None).await?,
            reservation["object_path"].as_str().unwrap_or_default()
        );
        assert_eq!(
            storage_path(
                &db,
                "scorm_package",
                &reservation,
                &sha,
                Some(&random_uuid()),
                None,
            )
            .await?,
            ""
        );
        assert_rejects_with(scorm_read(&absent_teacher).await, "42501");
        assert_eq!(
            scorm_download(&learner).await?["version_id"],
            reservation["version_id"]
        );
        assert_rejects_with(
            scorm_write(&learner, "complete", json!({ "item_id": "unknown" })).await,
            "22023",
        );
        assert_eq!(
            scorm_write(&learner, "complete", json!({ "item_id": "first" }))
                .await?
                .trim(),
            "t"
        );
        assert_eq!(
            scorm_read(&learner).await?["packages"][0]["completed"],
            json!(["first"])
        );
        assert_eq!(
            scorm_read(&admin).await?["packages"][0]["completed"],
            json!([])
        );

        let h5p: Value = serde_json::from_str(
            &db.actor(
                &admin,
                &format!(
                    "{}select public.reserve_course_h5p_package({},'example.h5p',120,{},{})",
                    gate("reserve_course_h5p_package", "POST"),
                    q(&run),
                    q(&random_uuid()),
                    q(&sha),
                ),
            )
            .await?,
        )?;
        verify_upload(&db, &h5p, &sha).await?;
        let h5p_publication = q(&json!({
            "title": "A fictional activity",
            "sha256": sha,
        })
        .to_string());
        let h5p_ver = h5p["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("h5p missing version_id"))?;
        assert_eq!(
            db.actor(
                &admin,
                &format!(
                    "{}select public.course_h5p_action({},{},'publish',{h5p_publication})",
                    gate("course_h5p_action", "POST"),
                    q(&run),
                    q(h5p_ver),
                ),
            )
            .await?,
            "t"
        );
        assert_eq!(
            storage_path(&db, "h5p_package", &h5p, &sha, Some(&run), None).await?,
            h5p["object_path"].as_str().unwrap_or_default()
        );
        assert_eq!(
            storage_path(&db, "h5p_package", &h5p, &sha, Some(&random_uuid()), None).await?,
            ""
        );

        let oversized_portfolio = format!(
            "{}select public.reserve_learning_portfolio_evidence('fixture.txt','text/plain',10000000,{},{})",
            gate("reserve_learning_portfolio_evidence", "POST"),
            q(&random_uuid()),
            q(&sha),
        );
        assert_rejects_with(
            db.actor(&learner, &oversized_portfolio).await,
            "Global upload quota reached",
        );

        db.sql(&format!(
            "update private.installation_verified_licence set expires_at=now()-interval '1 second'
      where installation_id={}",
            q(&installation),
        ))
        .await?;
        assert_eq!(read(&admin, true).await?["can_moderate"], false);
        assert_eq!(scorm_read(&admin).await?["can_publish"], false);
        assert_eq!(
            scorm_read(&learner).await?["packages"][0]["completed"],
            json!(["first"])
        );
        assert_rejects_with(scorm_write(&admin, "withdraw", json!({})).await, "42501");
        assert_eq!(read(&learner, true).await?["own_entry"], learner_entry);
        assert_eq!(
            download(&learner, true).await?["version_id"],
            attachment["version_id"]
        );
        assert_rejects_with(
            write(&learner, "withdraw", json!({ "revision": 1 }), true).await,
            "42501",
        );
        assert_rejects_with(
            write(&learner, "withdraw", json!({ "revision": 1 }), false).await,
            "42501",
        );

        db.sql(&format!(
            "update private.installation_verified_licence set grace_until=now()-interval '1 second'
      where installation_id={}",
            q(&installation),
        ))
        .await?;
        assert_rejects_with(read(&admin, true).await, "42501");
        assert_rejects_with(download(&learner, true).await, "42501");
        assert_rejects_with(download(&learner, false).await, "42501");
        assert_rejects_with(scorm_read(&learner).await, "42501");
        assert_rejects_with(read(&learner, false).await, "42501");

        println!(
            "PASS {edition} peer moderation and scoped attachment in active, grace and expired licence"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_peer_feedback_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_course_peer_feedback_self_hosted") {
        return;
    }
    run_edition("customer-self-hosted")
        .await
        .expect("db_academy_course_peer_feedback_self_hosted failed");
}

#[tokio::test]
async fn db_academy_course_peer_feedback_managed() {
    if !qa::require_portal_test_mode("db_academy_course_peer_feedback_managed") {
        return;
    }
    run_edition("customer-managed")
        .await
        .expect("db_academy_course_peer_feedback_managed failed");
}
