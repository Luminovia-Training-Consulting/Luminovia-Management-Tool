//! Ported from `scripts/academy-course-h5p-import-db-tests.mjs`.
//! Verify active-only H5P import and scoped attribution in both dedicated Academy editions.

use serde_json::{Value, json};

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

async fn submit_question(db: &TestDatabase, who: &str, command: &str) -> Result<String, QaError> {
    db.actor(
        who,
        &format!("{}{command}", gate("course_h5p_question_import", "POST")),
    )
    .await
}

async fn submit_collection(db: &TestDatabase, who: &str, command: &str) -> Result<String, QaError> {
    db.actor(
        who,
        &format!("{}{command}", gate("course_h5p_collection_import", "POST")),
    )
    .await
}

async fn read_question_bank(db: &TestDatabase, admin: &str, run: &str) -> Result<Value, QaError> {
    db.actor_json(
        admin,
        &format!(
            "{}select public.course_question_bank({})",
            gate("course_question_bank", "GET"),
            q(run),
        ),
    )
    .await
}

fn assert_rejects_42501<T: std::fmt::Debug>(res: Result<T, QaError>) {
    let err = res.expect_err("expected 42501 failure");
    assert!(err.matches("42501"), "expected 42501, got {err}");
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_hfivep_import", move |db| async move {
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
        let date = |offset: i64| format_utc_millis(now + offset * 86_400_000);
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

        let attribution = json!({
            "title": "Fictional Academy true/false",
            "language": "en",
            "library": "H5P.TrueFalse 1.8",
            "license": "CC0-1.0",
            "authors": [],
            "source_url": null,
            "license_notice": null,
            "changes": [],
        });
        let question = json!({
            "prompt": "The sample is synthetic.",
            "options": ["True", "False"],
            "correct": 0,
        });
        let payload = json!({
            "package_sha256": "ab".repeat(32),
            "attribution": attribution,
            "question": question,
        });

        let command = format!(
            "select public.course_h5p_question_import({},{})",
            q(&run),
            q(&payload.to_string()),
        );

        assert_rejects_42501(submit_question(&db, &learner, &command).await);
        assert_rejects_42501(submit_question(&db, &absent_teacher, &command).await);

        let imported: Value = serde_json::from_str(submit_question(&db, &admin, &command).await?.trim())?;
        assert_eq!(imported["revision"], 1);
        assert_eq!(imported["h5p_attribution"], payload["attribution"]);

        let mut collection_attribution = payload["attribution"].clone();
        collection_attribution["title"] = json!("Fictional collection");
        collection_attribution["library"] = json!("H5P.SingleChoiceSet 1.11");

        let mut q1 = payload["question"].clone();
        q1["prompt"] = json!("Item one");
        let mut q2 = payload["question"].clone();
        q2["prompt"] = json!("Item two");

        let collection = json!({
            "package_sha256": "ac".repeat(32),
            "attribution": collection_attribution,
            "questions": [
                {
                    "question": q1,
                    "library": "H5P.SingleChoiceSet 1.11",
                    "subcontent": null,
                },
                {
                    "question": q2,
                    "library": "H5P.SingleChoiceSet 1.11",
                    "subcontent": null,
                },
            ],
        });

        let collection_command = format!(
            "select public.course_h5p_collection_import({},{})",
            q(&run),
            q(&collection.to_string()),
        );

        assert_rejects_42501(submit_collection(&db, &learner, &collection_command).await);
        assert_rejects_42501(submit_collection(&db, &absent_teacher, &collection_command).await);

        let collection_receipt: Value =
            serde_json::from_str(submit_collection(&db, &admin, &collection_command).await?.trim())?;
        assert_eq!(
            collection_receipt["questions"]
                .as_array()
                .expect("questions array")
                .len(),
            2
        );
        let retried_collection: Value =
            serde_json::from_str(submit_collection(&db, &admin, &collection_command).await?.trim())?;
        assert_eq!(retried_collection, collection_receipt);

        db.sql(&format!(
            "update private.installation_verified_licence set expires_at=now()-interval '1 second'
      where installation_id={}",
            q(&installation),
        ))
        .await?;

        let grace_bank = read_question_bank(&db, &admin, &run).await?;
        let grace_items = grace_bank["items"].as_array().expect("bank items array");
        assert_eq!(grace_items[0]["can_edit"], false);
        let found_imported = grace_items
            .iter()
            .find(|item| item["id"] == imported["id"])
            .expect("imported item in bank");
        assert_eq!(found_imported["h5p_attribution"], payload["attribution"]);

        assert_rejects_42501(submit_question(&db, &admin, &command).await);
        assert_rejects_42501(db.actor(&admin, &command).await);
        assert_rejects_42501(submit_collection(&db, &admin, &collection_command).await);
        assert_rejects_42501(db.actor(&admin, &collection_command).await);

        let question_ids = collection_receipt["questions"]
            .as_array()
            .expect("collection questions");
        let grace_items_after = read_question_bank(&db, &admin, &run).await?;
        let matched_attributions: Vec<&Value> = grace_items_after["items"]
            .as_array()
            .expect("bank items array")
            .iter()
            .filter(|item| question_ids.iter().any(|question| question["id"] == item["id"]))
            .map(|item| &item["h5p_attribution"])
            .collect();
        assert_eq!(
            matched_attributions,
            vec![&collection["attribution"], &collection["attribution"]]
        );

        db.sql(&format!(
            "update private.installation_verified_licence set grace_until=now()-interval '1 second'
      where installation_id={}",
            q(&installation),
        ))
        .await?;
        assert_rejects_42501(read_question_bank(&db, &admin, &run).await);

        println!(
            "PASS {edition} H5P attribution during active/grace and denied writes after expiry"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_h5p_import() {
    if !qa::require_portal_test_mode("db_academy_course_h5p_import") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        run_edition(edition)
            .await
            .expect("db_academy_course_h5p_import failed");
    }
}
