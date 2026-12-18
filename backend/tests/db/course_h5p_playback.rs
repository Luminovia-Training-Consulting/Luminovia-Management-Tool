//! Ported from `scripts/course-h5p-playback-db-tests.mjs`.
//! Exercise scan-bound H5P publication, progress and scope in all installation editions.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::{QaError, random_uuid};

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err("expected query/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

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

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("course_hfivep_runtime", move |db| async move {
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
        let date = |offset: i64| -> Result<String, QaError> {
            format_utc_millis(now + offset * 86_400_000)
        };

        if edition != "internal" {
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
        }

        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at) values
        ({adm},'manager@example.invalid',now()), ({abs},'lecturer@example.invalid',now()),
        ({lrn},'participant@example.invalid',now());
      insert into public.user_roles(user_id,role) values
        ({adm},'admin'), ({abs},'lecturer'), ({lrn},'participant');
      insert into public.organisations(id,name) values ({comp},'Fictional Academy');
      insert into public.course_templates(id,title) values ({tmpl},'Fictional Academy course');
      insert into public.course_runs(id,template_id,organisation_id,published)
        values ({run},{tmpl},{comp},true);
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
        values ({run},now()-interval '2 hours',now()-interval '1 hour');
      insert into private.company_participant_link_requests
        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {lreq},{comp},{adm},{req},luminovia_user_id,id,'accepted',now()+interval '1 day'
        from public.profiles where id={lrn};
      insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values ({comp},{lrn},'active',{lreq},{adm},now());
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values ({run},{lrn},'enrolled',{adm});
    ",
            adm = q(&admin),
            abs = q(&absent_teacher),
            lrn = q(&learner),
            comp = q(&company),
            tmpl = q(&template),
            run = q(&run),
            lreq = q(&link_request),
            req = q(&random_uuid()),
        ))
        .await?;

        if edition == "internal" {
            db.actor(
                &admin,
                &format!(
                    "select public.set_company_premium({},true,0,{})",
                    q(&company),
                    q(&random_uuid())
                ),
            )
            .await?;
        }

        let digest = "ab".repeat(32);
        let client_id = random_uuid();

        let reserve = |who: &str, hash: &str, request_id: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "{}select public.reserve_course_h5p_package({},'fictional-activity.h5p',420,{},{})",
                gate("reserve_course_h5p_package", "POST"),
                q(&run),
                q(request_id),
                q(hash),
            );
            async move { db.actor_json(&who, &stmt).await }
        };
        let read = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "{}select public.course_h5p_packages({})",
                gate("course_h5p_packages", "GET"),
                q(&run),
            );
            async move { db.actor_json(&who, &stmt).await }
        };

        assert_rejects_with(reserve(&learner, &digest, &client_id).await, "42501");
        assert_rejects_with(
            reserve(&absent_teacher, &digest, &client_id).await,
            "42501",
        );
        let reservation = reserve(&admin, &digest, &client_id).await?;
        assert_eq!(reserve(&admin, &digest, &client_id).await?, reservation);
        assert_rejects_with(
            reserve(&admin, &"cd".repeat(32), &client_id).await,
            "PT409",
        );

        let document = reservation["document_id"]
            .as_str()
            .expect("document_id")
            .to_owned();
        let version = reservation["version_id"]
            .as_str()
            .expect("version_id")
            .to_owned();

        let status = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "{}select public.course_h5p_upload_status({},{},{})",
                gate("course_h5p_upload_status", "POST"),
                q(&run),
                q(&document),
                q(&version),
            );
            async move { db.actor_json(&who, &stmt).await }
        };
        let download = |who: &str, target: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "{}select public.course_h5p_download({},{})",
                gate("course_h5p_download", "POST"),
                q(&run),
                q(target),
            );
            async move { db.actor_json(&who, &stmt).await }
        };
        let command = |who: &str, action: &str, payload: &Value, target: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let payload_str = serde_json::to_string(payload).expect("serialize payload");
            let stmt = format!(
                "{}select public.course_h5p_action({},{},{},{})",
                gate("course_h5p_action", "POST"),
                q(&run),
                q(target),
                q(action),
                q(&payload_str),
            );
            async move { db.actor(&who, &stmt).await }
        };

        let publication = json!({ "title": "Fictional activity", "sha256": digest });
        assert_eq!(status(&admin).await?["sha256"], digest);
        assert_rejects_with(status(&learner).await, "42501");
        assert_eq!(read(&learner).await?["packages"], json!([]));
        assert_rejects_with(download(&admin, &version).await, "42501");
        assert_rejects_with(
            command(&admin, "publish", &publication, &version).await,
            "42501",
        );

        let scanner_ver = if edition == "internal" {
            "Luminovia file format validation v1"
        } else {
            "Academy file validation v1 (no malware scan)"
        };
        db.sql(&format!(
            "
      update public.document_versions set status='clean', sha256={dig}, scanner_version={sc}
        where id={ver};
      update public.documents set status='clean', current_version_id={ver}
        where id={doc};
    ",
            dig = q(&digest),
            sc = q(scanner_ver),
            ver = q(&version),
            doc = q(&document),
        ))
        .await?;

        assert_rejects_with(
            command(&learner, "publish", &publication, &version).await,
            "42501",
        );
        assert_rejects_with(
            command(
                &admin,
                "publish",
                &json!({ "title": "Fictional activity", "sha256": "cd".repeat(32) }),
                &version,
            )
            .await,
            "22023",
        );
        assert_eq!(command(&admin, "publish", &publication, &version).await?, "t");
        assert_eq!(command(&admin, "publish", &publication, &version).await?, "t");
        assert_rejects_with(
            command(
                &admin,
                "publish",
                &json!({ "title": "Changed title", "sha256": digest }),
                &version,
            )
            .await,
            "PT409",
        );

        assert_eq!(download(&learner, &version).await?["version_id"], version);
        assert_rejects_with(download(&absent_teacher, &version).await, "42501");
        assert_rejects_with(
            command(
                &admin,
                "progress",
                &json!({ "completed": true, "score": 1 }),
                &version,
            )
            .await,
            "42501",
        );
        assert_rejects_with(
            command(
                &learner,
                "progress",
                &json!({ "completed": true, "score": 1.1 }),
                &version,
            )
            .await,
            "22023",
        );
        assert_eq!(
            command(
                &learner,
                "progress",
                &json!({ "completed": true, "score": 0.8 }),
                &version,
            )
            .await?,
            "t"
        );
        assert_eq!(
            command(
                &learner,
                "progress",
                &json!({ "completed": false, "score": 0.2 }),
                &version,
            )
            .await?,
            "t"
        );
        assert_eq!(
            read(&learner).await?["packages"][0]["progress"],
            json!({ "completed": true, "score": 0.8 })
        );
        assert_eq!(
            read(&admin).await?["packages"][0]["progress"],
            Value::Null
        );

        let export_completion = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "{}select public.course_xapi_statements({}, now()-interval '1 hour', now()+interval '1 hour')",
                gate("course_xapi_statements", "GET"),
                q(&run),
            );
            async move { db.actor_json(&who, &stmt).await }
        };

        assert_rejects_with(export_completion(&learner).await, "42501");
        let completion: Vec<Value> = export_completion(&admin).await?["statements"]
            .as_array()
            .expect("statements array")
            .iter()
            .filter(|entry| {
                entry["object"]["id"]
                    .as_str()
                    .is_some_and(|s| s.contains("/h5p/"))
            })
            .cloned()
            .collect();
        assert_eq!(completion.len(), 1);
        assert_eq!(
            completion[0]["verb"]["id"],
            "http://adlnet.gov/expapi/verbs/completed"
        );
        assert_eq!(completion[0]["result"], json!({ "completion": true }));
        let completion_str = serde_json::to_string(&completion)?;
        assert!(!completion_str.contains(&learner));
        assert!(!completion_str.contains(&version));
        let reexported = export_completion(&admin).await?;
        let found = reexported["statements"]
            .as_array()
            .expect("statements")
            .iter()
            .find(|entry| entry["id"] == completion[0]["id"])
            .expect("matching statement");
        assert_eq!(*found, completion[0]);

        let toggle = |enabled: bool, expected: i64| {
            let db = db.clone();
            let admin = admin.clone();
            let company = company.clone();
            async move {
                db.actor(
                    &admin,
                    &format!(
                        "select public.set_company_premium({},{enabled},{expected},{})",
                        q(&company),
                        q(&random_uuid())
                    ),
                )
                .await
            }
        };
        if edition == "internal" {
            toggle(false, 1).await?;
            assert_eq!(read(&learner).await?["packages"], json!([]));
            assert_rejects_with(download(&learner, &version).await, "42501");
            assert_rejects_with(
                command(
                    &learner,
                    "progress",
                    &json!({ "completed": true, "score": 1 }),
                    &version,
                )
                .await,
                "42501",
            );
            assert_rejects_with(export_completion(&admin).await, "42501");
        }

        let practice = reserve(&admin, &digest, &random_uuid()).await?;
        let practice_doc = practice["document_id"]
            .as_str()
            .expect("practice document_id")
            .to_owned();
        let practice_ver = practice["version_id"]
            .as_str()
            .expect("practice version_id")
            .to_owned();

        let scan = |action: &str,
                    target_document: &str,
                    hash: Option<&str>,
                    lease: Option<&str>,
                    receipt: Option<&str>| {
            let inputs = [
                Some(target_document),
                Some(practice_ver.as_str()),
                Some(action),
                lease,
                hash,
                receipt,
            ];
            let args = inputs
                .iter()
                .map(|v| match v {
                    None => "null".to_owned(),
                    Some(s) => q(s),
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("select public.learning_upload_scan({args});")
        };
        let worker = |statement: String| {
            let db = db.clone();
            async move {
                db.sql(&format!(
                    "begin;set local role service_role;{}{statement}commit;",
                    gate("learning_upload_scan", "POST"),
                ))
                .await
            }
        };

        // The scan worker must recheck the owned reservation and current uploader before scanning.
        assert_rejects_with(
            db.actor(
                &admin,
                &scan("begin", &practice_doc, Some(&digest), None, None),
            )
            .await,
            "42501",
        );
        assert_rejects_with(
            worker(scan("begin", &document, Some(&digest), None, None)).await,
            "42501",
        );
        assert_rejects_with(
            worker(scan(
                "begin",
                &practice_doc,
                Some(&"cd".repeat(32)),
                None,
                None,
            ))
            .await,
            "42501",
        );
        db.sql(&format!(
            "update public.profiles set active=false where id={};",
            q(&admin)
        ))
        .await?;
        assert_rejects_with(
            worker(scan("begin", &practice_doc, Some(&digest), None, None)).await,
            "42501",
        );
        db.sql(&format!(
            "update public.profiles set active=true where id={};",
            q(&admin)
        ))
        .await?;

        // Standard practice uses the real worker and the exact reservation lease.
        let lease = worker(scan("begin", &practice_doc, Some(&digest), None, None)).await?;
        assert!(
            lease.len() == 36
                && lease
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-')),
            "expected UUID lease, got {lease}"
        );
        let receipt = if edition == "internal" {
            "Luminovia file format validation v1"
        } else {
            "Academy file validation v1 (no malware scan)"
        };
        assert_eq!(
            worker(scan(
                "clean",
                &practice_doc,
                Some(&digest),
                Some(&lease),
                Some(receipt),
            ))
            .await?,
            lease
        );
        assert_eq!(
            worker(scan("end", &practice_doc, None, Some(&lease), None)).await?,
            lease
        );

        let practice_publication = json!({
            "title": "Fictional practice",
            "sha256": digest,
            "practice": true,
        });
        if edition == "internal" {
            assert_rejects_with(
                command(&admin, "publish", &publication, &practice_ver).await,
                "42501",
            );
        }
        assert_eq!(
            command(&admin, "publish", &practice_publication, &practice_ver).await?,
            "t"
        );
        assert_eq!(
            download(&learner, &practice_ver).await?["version_id"],
            practice_ver
        );
        assert_rejects_with(
            download(&absent_teacher, &practice_ver).await,
            "42501",
        );
        assert_rejects_with(
            command(
                &learner,
                "progress",
                &json!({ "completed": true, "score": 1 }),
                &practice_ver,
            )
            .await,
            "42501",
        );
        command(
            &learner,
            "progress",
            &json!({ "completed": true, "score": null }),
            &practice_ver,
        )
        .await?;
        let learner_packages = read(&learner).await?;
        let practice_pkg = learner_packages["packages"]
            .as_array()
            .expect("packages array")
            .iter()
            .find(|p| p["id"] == practice_ver)
            .expect("practice package");
        assert_eq!(
            *practice_pkg,
            json!({
                "id": practice_ver,
                "title": "Fictional practice",
                "sha256": digest,
                "practice": true,
                "progress": { "completed": true, "score": null },
            })
        );
        if edition == "internal" {
            toggle(true, 2).await?;
            let after_toggle = read(&learner).await?;
            let main_pkg = after_toggle["packages"]
                .as_array()
                .expect("packages array")
                .iter()
                .find(|p| p["id"] == version)
                .expect("main package");
            assert_eq!(
                main_pkg["progress"],
                json!({ "completed": true, "score": 0.8 })
            );
        }
        assert_rejects_with(
            command(
                &admin,
                "publish",
                &json!({
                    "title": "Fictional practice",
                    "sha256": digest,
                    "practice": false,
                }),
                &practice_ver,
            )
            .await,
            "PT409",
        );
        let completion_after: Vec<Value> = export_completion(&admin).await?["statements"]
            .as_array()
            .expect("statements")
            .iter()
            .filter(|entry| {
                entry["object"]["id"]
                    .as_str()
                    .is_some_and(|s| s.contains("/h5p/"))
            })
            .cloned()
            .collect();
        assert_eq!(completion_after, completion);

        if edition != "internal" {
            db.sql(&format!(
                "update private.installation_verified_licence set expires_at=now()-interval '1 second' where installation_id={}",
                q(&installation)
            ))
            .await?;
            assert_eq!(read(&admin).await?["can_publish"], false);
            assert_eq!(read(&learner).await?["can_complete"], false);
            assert_eq!(download(&learner, &version).await?["version_id"], version);
            assert_eq!(
                download(&learner, &practice_ver).await?["version_id"],
                practice_ver
            );
            assert_rejects_with(
                command(
                    &learner,
                    "progress",
                    &json!({ "completed": true, "score": 1 }),
                    &version,
                )
                .await,
                "42501",
            );
            assert_rejects_with(
                command(&admin, "withdraw", &json!({}), &version).await,
                "42501",
            );
            db.sql(&format!(
                "update private.installation_verified_licence set grace_until=now()-interval '1 second' where installation_id={}",
                q(&installation)
            ))
            .await?;
            assert_rejects_with(read(&learner).await, "42501");
            assert_rejects_with(download(&learner, &version).await, "42501");
            db.sql(&format!(
                "update private.installation_verified_licence set expires_at=now()+interval '1 day',grace_until=now()+interval '2 days' where installation_id={}",
                q(&installation)
            ))
            .await?;
        }

        assert_eq!(
            command(&admin, "withdraw", &json!({}), &practice_ver).await?,
            "t"
        );
        assert_eq!(command(&admin, "withdraw", &json!({}), &version).await?, "t");
        assert_eq!(command(&admin, "withdraw", &json!({}), &version).await?, "t");
        assert_eq!(read(&learner).await?["packages"], json!([]));
        assert_rejects_with(download(&learner, &version).await, "42501");
        assert_rejects_with(
            command(
                &learner,
                "progress",
                &json!({ "completed": true, "score": 1 }),
                &version,
            )
            .await,
            "42501",
        );

        println!(
            "PASS {edition} H5P scan-bound publication, exact downloads, private progress, licence and withdrawal"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_course_h5p_playback() {
    if !qa::require_portal_test_mode("db_course_h5p_playback") {
        return;
    }

    for edition in ["internal", "customer-self-hosted", "customer-managed"] {
        run_edition(edition)
            .await
            .unwrap_or_else(|e| panic!("db_course_h5p_playback ({edition}) failed: {e}"));
    }
}
