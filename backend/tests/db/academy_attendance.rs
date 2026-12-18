//! Ported from `scripts/academy-attendance-db-tests.mjs`.
//! Verifies the exact leased academy register and learner privacy for both editions.

use serde_json::{Value, json};

use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::{QaError, random_uuid, sha256_hex};

const READ: &str = "course_session_register";
const WRITE: &str = "save_course_session_attendance";
const IMPORT_WRITE: &str = "import_course_session_attendance";

fn gate(name: &str, method: &str) -> String {
    format!(
        "set local request.path={};set local request.method={}; select public.require_portal_access();",
        q(&format!("/rpc/{name}")),
        q(method),
    )
}

fn validate_response(name: &str, value: Value) -> Result<Value, QaError> {
    ContractValidator::academy().validate_rpc_response(name, 200, &value)?;
    Ok(value)
}

struct SaveOptions<'a> {
    exact: &'a str,
    target: &'a str,
    note: &'a str,
    reason: &'a str,
    arrival: &'a str,
}

impl<'a> SaveOptions<'a> {
    fn defaults(exact: &'a str, target: &'a str) -> Self {
        Self {
            exact,
            target,
            note: "",
            reason: "",
            arrival: "null",
        }
    }
}

fn opt_q(item: Option<&str>) -> String {
    match item {
        Some(value) => q(value),
        None => "null".to_owned(),
    }
}

fn imported_entry(user_id: &str, expected_version: i64) -> Value {
    json!({
        "user_id": user_id,
        "expected_version": expected_version,
        "status": "excused",
        "arrival_at": null,
        "departure_at": null,
        "note": "Fictional imported register entry",
        "reason": "Confirmed structured record",
    })
}

fn find_row<'a>(register: &'a Value, user_id: &str) -> &'a Value {
    register["rows"]
        .as_array()
        .expect("register rows must be array")
        .iter()
        .find(|entry| entry["user_id"].as_str() == Some(user_id))
        .expect("register row for user_id must exist")
}

fn assert_rejected_code(res: Result<impl std::fmt::Debug, QaError>, expected: &str) {
    let err = res.expect_err(&format!("expected failure matching {expected}"));
    assert!(err.matches(expected), "expected {expected}, got {err}");
}

#[tokio::test]
async fn db_academy_attendance() {
    if !crate::qa::require_portal_test_mode("db_academy_attendance") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        with_default_test_database("academy_session_register", |db| async move {
            let installation = random_uuid();
            let manager = random_uuid();
            let teacher = random_uuid();
            let client = random_uuid();
            let foreign_client = random_uuid();
            let outside = random_uuid();
            let learner = random_uuid();
            let peer = random_uuid();
            let org = random_uuid();
            let foreign_org = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let foreign_run = random_uuid();
            let session = random_uuid();
            let future = random_uuid();
            let foreign_session = random_uuid();
            let consent = random_uuid();
            let peer_consent = random_uuid();
            let document = random_uuid();
            let version = random_uuid();
            let share = random_uuid();

            let key = AcademyKeyPair::generate()?;
            let now = now_ms();
            let date = |offset: i64| format_utc_millis(now + offset * 86_400_000);
            let terms = AcademyTerms {
                installation_id: installation.clone(),
                edition: edition.to_owned(),
                release_commit: "ab".repeat(20),
                issued_at: date(-8)?,
                starts_at: date(-5)?,
                expires_at: date(20)?,
                grace_until: date(25)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 15,
                    storage_bytes: 1_000_000,
                    api_requests_per_minute: 60,
                },
            };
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

            let users = [
                (manager.as_str(), "admin"),
                (teacher.as_str(), "lecturer"),
                (client.as_str(), "client"),
                (foreign_client.as_str(), "client"),
                (outside.as_str(), "lecturer"),
                (learner.as_str(), "participant"),
                (peer.as_str(), "participant"),
            ];
            let users_values = users
                .iter()
                .map(|(id, _)| format!("({}, {},now())", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            let roles_values = users
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");
            let membership_sql = [(learner.as_str(), consent.as_str()), (peer.as_str(), peer_consent.as_str())]
                .iter()
                .map(|(member, association)| {
                    format!(
                        "\n      insert into private.company_participant_link_requests\n        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)\n        select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '2 days'\n        from public.profiles where id={};\n      insert into private.company_participant_memberships\n        (organisation_id,user_id,status,link_request_id,invited_by,joined_at)\n        values({},{},'active',{},{},now());\n      insert into public.course_enrolments(course_run_id,user_id,enrolled_by,status)\n        values({},{},{},'enrolled');",
                        q(association),
                        q(&org),
                        q(&manager),
                        q(&random_uuid()),
                        q(member),
                        q(&org),
                        q(member),
                        q(association),
                        q(&manager),
                        q(&run),
                        q(member),
                        q(&manager),
                    )
                })
                .collect::<Vec<_>>()
                .join("");

            db.sql(&format!(
                "insert into auth.users(id,email,email_confirmed_at) values\n      {users_values};\n      insert into public.user_roles(user_id,role) values\n      {roles_values};\n      update public.profiles set display_name='Fictional learner' where id={};\n      update public.profiles set display_name='Fictional other learner' where id={};\n      insert into public.organisations(id,name) values\n        ({},'Fictional Academy'),({},'Fictional Partner');\n      insert into public.client_organisation_memberships(user_id,organisation_id)\n        values({},{}),({},{});\n      insert into public.course_templates(id,title) values({},'Fictional exact register');\n      insert into public.course_runs(id,template_id,organisation_id,time_zone)\n        values({},{},{},'Australia/Brisbane'),\n          ({},{},{},'Australia/Brisbane');\n      insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values\n        ({},{},now()+interval '1 day',now()+interval '25 hours'),\n        ({},{},now()+interval '2 days',now()+interval '49 hours'),\n        ({},{},now()+interval '3 days',now()+interval '73 hours');{membership_sql}",
                q(&learner),
                q(&peer),
                q(&org),
                q(&foreign_org),
                q(&client),
                q(&org),
                q(&foreign_client),
                q(&foreign_org),
                q(&template),
                q(&run),
                q(&template),
                q(&org),
                q(&foreign_run),
                q(&template),
                q(&foreign_org),
                q(&session),
                q(&run),
                q(&future),
                q(&run),
                q(&foreign_session),
                q(&foreign_run),
            ))
            .await?;

            let register = |who: &str, exact: &str, course: &str, method: &str| {
                let db = &db;
                let stmt = format!(
                    "{}select public.course_session_register({},{})",
                    gate(READ, method),
                    q(course),
                    q(exact),
                );
                let who = who.to_owned();
                async move {
                    let value = db.actor_json(&who, &stmt).await?;
                    validate_response(READ, value)
                }
            };

            let summary = |who: &str, course: &str| {
                let db = &db;
                let stmt = format!(
                    "{}select public.course_attendance_summary({})",
                    gate("course_attendance_summary", "POST"),
                    q(course),
                );
                let who = who.to_owned();
                async move {
                    let value = db.actor_json(&who, &stmt).await?;
                    validate_response("course_attendance_summary", value)
                }
            };


            let save_sql = |status: &str, expected: i64, opts: SaveOptions<'_>| {
                format!(
                    "select public.save_course_session_attendance({},{},{},{},{},null,{},{},{expected})",
                    q(&run),
                    q(opts.exact),
                    q(opts.target),
                    q(status),
                    opts.arrival,
                    q(opts.note),
                    q(opts.reason),
                )
            };

            let save = |who: &str, status: &str, expected: i64, opts: SaveOptions<'_>| {
                let db = &db;
                let stmt = format!("{}{}", gate(WRITE, "POST"), save_sql(status, expected, opts));
                let who = who.to_owned();
                async move {
                    let value = db.actor_json(&who, &stmt).await?;
                    validate_response(WRITE, value)
                }
            };

            let import_sql = |rows: &[Value], exact: &str, course: &str| -> Result<String, QaError> {
                let payload = serde_json::to_string(rows)?;
                Ok(format!(
                    "select public.import_course_session_attendance({},{},{}::jsonb)",
                    q(course),
                    q(exact),
                    q(&payload),
                ))
            };

            let import_rows = |who: &str, rows: &[Value], exact: &str, course: &str| {
                let db = &db;
                let sql_res = import_sql(rows, exact, course);
                let who = who.to_owned();
                async move {
                    let inner = sql_res?;
                    let stmt = format!("{}{}", gate(IMPORT_WRITE, "POST"), inner);
                    let value = db.actor_json(&who, &stmt).await?;
                    validate_response(IMPORT_WRITE, value)
                }
            };

            let report = |who: &str, exact: &str| {
                let db = &db;
                let stmt = format!(
                    "{}select public.course_document_access('attendance',{})",
                    gate("course_document_access", "POST"),
                    q(exact),
                );
                let who = who.to_owned();
                async move { db.actor_json(&who, &stmt).await }
            };

            let set_profile = |enabled: bool, release: &str| {
                let db = &db;
                let stmt = format!(
                    "select private.configure_academy_course_access({},{},{enabled})",
                    q(&installation),
                    q(release),
                );
                async move { db.sql(&stmt).await }
            };

            let renew = |updated: AcademyTerms| {
                let db = &db;
                async move {
                    let wire = serde_json::to_string(&updated)?;
                    db.sql(&format!(
                        "select private.apply_verified_installation_licence({}::jsonb)",
                        q(&wire),
                    ))
                    .await
                }
            };

            assert_rejected_code(register(&manager, &session, &run, "POST").await, "42501");
            assert_rejected_code(report(&manager, &session).await, "42501");
            assert_rejected_code(
                db.actor(&manager, &save_sql("present", 0, SaveOptions::defaults(&session, &learner)))
                    .await,
                "42501",
            );
            assert_rejected_code(
                db.actor(
                    &manager,
                    &import_sql(&[imported_entry(&learner, 0)], &session, &run)?,
                )
                .await,
                "42501",
            );

            set_profile(true, &terms.release_commit).await?;
            for who in [&learner, &peer, &foreign_client, &teacher, &outside] {
                assert_rejected_code(register(who, &session, &run, "POST").await, "42501");
                assert_rejected_code(
                    save(who, "absent", 0, SaveOptions::defaults(&session, &learner)).await,
                    "42501",
                );
                assert_rejected_code(
                    import_rows(who, &[imported_entry(&learner, 0)], &session, &run).await,
                    "42501",
                );
            }

            let assignment = db
                .actor_json(
                    &manager,
                    &format!(
                        "{}select public.academy_assign_course_instructor({},{},{})",
                        gate("academy_assign_course_instructor", "POST"),
                        q(&run),
                        q(&teacher),
                        q(&random_uuid()),
                    ),
                )
                .await?;
            assert_eq!(assignment["status"], "confirmed");
            assert_eq!(
                register(&client, &session, &run, "GET").await?["rows"]
                    .as_array()
                    .map(Vec::len),
                Some(2)
            );
            assert_eq!(
                register(&teacher, &session, &run, "POST").await?["time_zone"],
                "Australia/Brisbane"
            );

            for who in [&learner, &peer, &foreign_client, &outside] {
                assert_rejected_code(report(who, &session).await, "42501");
            }
            assert_rejected_code(report(&teacher, &foreign_session).await, "42501");
            assert_rejected_code(report(&client, &foreign_session).await, "42501");
            assert_rejected_code(report(&manager, &run).await, "42501");
            assert_rejected_code(register(&teacher, &foreign_session, &run, "POST").await, "42501");
            assert_rejected_code(
                register(&client, &foreign_session, &foreign_run, "POST").await,
                "42501",
            );
            assert_rejected_code(
                save(&teacher, "present", 0, SaveOptions::defaults(&session, &learner)).await,
                "42501",
            );
            assert_rejected_code(
                import_rows(&teacher, &[imported_entry(&learner, 0)], &session, &run).await,
                "42501",
            );
            assert_rejected_code(
                db.actor(&manager, &gate("course_workspace_action", "POST"))
                    .await,
                "42501",
            );
            assert_rejected_code(
                db.actor(&manager, &gate("attach_course_session_evidence", "GET"))
                    .await,
                "42501",
            );
            assert_rejected_code(db.actor(&teacher, &gate(WRITE, "GET")).await, "42501");
            assert_rejected_code(db.actor(&teacher, &gate(WRITE, "HEAD")).await, "42501");
            assert_rejected_code(db.actor(&teacher, &gate(IMPORT_WRITE, "GET")).await, "42501");
            assert_rejected_code(db.actor(&teacher, &gate(IMPORT_WRITE, "HEAD")).await, "42501");
            assert_rejected_code(
                db.sql(&format!("set role service_role; {}", gate(READ, "POST")))
                    .await,
                "42501",
            );
            assert_rejected_code(
                db.sql(&format!("set role service_role; {}", gate(IMPORT_WRITE, "POST")))
                    .await,
                "42501",
            );

            // Move the first fixture session across its start for register acceptance.
            // Leave the technical allocation pending so its ordinary release is tested below.
            db.sql(&format!(
                "update public.course_sessions set starts_at=now()-interval '2 hours',ends_at=now()-interval '1 hour' where id={};\n      insert into public.documents (id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n      values({},{},{},'personal','material','private attendance.pdf','application/pdf',25,'clean',{});\n      insert into public.document_versions (id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\n      values({},{},{},{},1,'fictional/attendance.pdf','private attendance.pdf','application/pdf',25,'clean',{});\n      insert into private.course_resources(id,run_id,version_id,audience,category,created_by)\n      values({},{},{},'client','report',{});\n      insert into private.course_attendance_evidence(session_id,resource_id,version_id,attached_by)\n      values({},{},{},{});",
                q(&session),
                q(&document),
                q(&teacher),
                q(&teacher),
                q(&random_uuid()),
                q(&version),
                q(&document),
                q(&teacher),
                q(&random_uuid()),
                q(&"b".repeat(64)),
                q(&share),
                q(&run),
                q(&version),
                q(&teacher),
                q(&session),
                q(&share),
                q(&version),
                q(&teacher),
            ))
            .await?;

            assert_eq!(
                register(&teacher, &session, &run, "POST").await?["evidence"],
                json!([])
            );

            let payload = "%PDF-1.7 Fictional scanned attendance evidence";
            let sha = sha256_hex(payload.as_bytes());

            let reservation = |who: &str, target: &str, client_id: &str, digest: &str| {
                let db = &db;
                let stmt = format!(
                    "{}select public.reserve_academy_attendance_pdf({},'Scanned sign-in sheet.pdf',{},{},{})",
                    gate("reserve_academy_attendance_pdf", "POST"),
                    q(target),
                    payload.len(),
                    q(client_id),
                    q(digest),
                );
                let who = who.to_owned();
                async move { db.actor_json(&who, &stmt).await }
            };

            let upload_status = |who: &str, file: &Value, target: &str, endpoint: &str| {
                let db = &db;
                let stmt = format!(
                    "{}select public.{endpoint}({},{},{})",
                    gate(endpoint, "POST"),
                    q(target),
                    q(file["document_id"].as_str().unwrap_or("")),
                    q(file["version_id"].as_str().unwrap_or("")),
                );
                let who = who.to_owned();
                async move {
                    let value = db.actor(&who, &stmt).await?;
                    if value.is_empty() {
                        Ok::<Value, QaError>(Value::Null)
                    } else {
                        Ok(serde_json::from_str(&value)?)
                    }
                }
            };

            let scan = |file: &Value,
                        action: &str,
                        lease: Option<&str>,
                        digest: Option<&str>,
                        scanner: Option<&str>| {
                let db = &db;
                let doc_id = file["document_id"].as_str().unwrap_or("");
                let ver_id = file["version_id"].as_str().unwrap_or("");
                let args = [
                    Some(doc_id),
                    Some(ver_id),
                    Some(action),
                    lease,
                    digest,
                    scanner,
                ]
                .into_iter()
                .map(opt_q)
                .collect::<Vec<_>>()
                .join(",");
                let stmt = format!(
                    "begin;set local role service_role;{}select public.academy_course_material_scan({args}); commit;",
                    gate("academy_course_material_scan", "POST"),
                );
                async move { db.sql(&stmt).await }
            };

            let attach = |who: &str, selected: &str, target: &str, course: &str| {
                let db = &db;
                let stmt = format!(
                    "{}select public.attach_course_session_evidence({},{},{})",
                    gate("attach_course_session_evidence", "POST"),
                    q(course),
                    q(target),
                    q(selected),
                );
                let who = who.to_owned();
                async move {
                    let value = db.actor_json(&who, &stmt).await?;
                    validate_response("attach_course_session_evidence", value)
                }
            };

            let download_evidence = |who: &str, id: &str, kind: &str| {
                let db = &db;
                let stmt = format!(
                    "{}select public.course_document_access({},{})",
                    gate("course_document_access", "POST"),
                    q(kind),
                    q(id),
                );
                let who = who.to_owned();
                async move { db.actor_json(&who, &stmt).await }
            };

            for who in [&learner, &foreign_client, &outside] {
                assert_rejected_code(
                    reservation(who, &session, &random_uuid(), &sha).await,
                    "42501",
                );
            }
            assert_rejected_code(
                reservation(&client, &foreign_session, &random_uuid(), &sha).await,
                "42501",
            );
            assert_rejected_code(attach(&teacher, &version, &session, &run).await, "42501");

            let request_id = random_uuid();
            let staged = reservation(&teacher, &session, &request_id, &sha).await?;
            assert_eq!(
                reservation(&teacher, &session, &request_id, &sha).await?,
                staged
            );
            assert_rejected_code(
                reservation(&teacher, &future, &request_id, &sha).await,
                "PT409",
            );
            assert_rejected_code(
                reservation(&teacher, &session, &request_id, &"c".repeat(64)).await,
                "PT409",
            );
            assert_eq!(
                upload_status(&teacher, &staged, &future, "academy_attendance_upload_status")
                    .await?,
                Value::Null
            );
            assert_eq!(
                upload_status(&teacher, &staged, &run, "academy_course_material_status").await?,
                Value::Null
            );
            assert_eq!(
                upload_status(&manager, &staged, &session, "academy_attendance_upload_status")
                    .await?,
                Value::Null
            );
            let staged_version_id = staged["version_id"]
                .as_str()
                .expect("staged version_id")
                .to_owned();
            let staged_document_id = staged["document_id"]
                .as_str()
                .expect("staged document_id")
                .to_owned();
            assert_rejected_code(
                attach(&teacher, &staged_version_id, &session, &run).await,
                "42501",
            );

            let draft_from_company =
                reservation(&client, &session, &random_uuid(), &sha).await?;
            let company_lease =
                scan(&draft_from_company, "begin", None, Some(&sha), None).await?;
            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
                q(&client),
                q(&org),
            ))
            .await?;
            assert_eq!(
                upload_status(
                    &client,
                    &draft_from_company,
                    &session,
                    "academy_attendance_upload_status",
                )
                .await?,
                Value::Null
            );
            assert_rejected_code(
                scan(
                    &draft_from_company,
                    "clean",
                    Some(&company_lease),
                    Some(&sha),
                    Some("Luminovia file format validation v1"),
                )
                .await,
                "42501",
            );
            scan(&draft_from_company, "end", Some(&company_lease), None, None).await?;
            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=null where user_id={} and organisation_id={}",
                q(&client),
                q(&org),
            ))
            .await?;
            assert_eq!(
                reservation(&manager, &session, &random_uuid(), &sha).await?["status"],
                "quarantined"
            );
            assert_rejected_code(
                scan(&staged, "begin", None, Some(&"d".repeat(64)), None).await,
                "42501",
            );
            let lease = scan(&staged, "begin", None, Some(&sha), None).await?;
            scan(
                &staged,
                "clean",
                Some(&lease),
                Some(&sha),
                Some("Academy file validation v1 (no malware scan)"),
            )
            .await?;
            scan(&staged, "end", Some(&lease), None, None).await?;
            assert_rejected_code(
                attach(&teacher, &staged_version_id, &future, &run).await,
                "42501",
            );
            assert_rejected_code(
                attach(&client, &staged_version_id, &session, &run).await,
                "42501",
            );
            assert_rejected_code(
                db.actor(
                    &teacher,
                    &format!(
                        "{}select public.academy_course_material_action({},'resource_share',{},'participants','material')",
                        gate("academy_course_material_action", "POST"),
                        q(&run),
                        q(&staged_version_id),
                    ),
                )
                .await,
                "42501",
            );

            let proof = attach(&teacher, &staged_version_id, &session, &run).await?;
            assert_eq!(
                attach(&teacher, &staged_version_id, &session, &run).await?,
                proof
            );
            assert_eq!(proof["resource_id"], Value::Null);
            assert_eq!(
                register(&client, &session, &run, "POST").await?["evidence"][0]["version_id"],
                staged["version_id"]
            );
            assert_eq!(
                register(&teacher, &future, &run, "POST").await?["evidence"],
                json!([])
            );
            let proof_id = proof["id"].as_str().expect("proof id").to_owned();
            for who in [&client, &manager, &teacher] {
                assert_eq!(
                    download_evidence(who, &proof_id, "attendance_evidence").await?["sha256"],
                    sha
                );
            }
            for who in [&learner, &foreign_client, &outside] {
                assert_rejected_code(
                    download_evidence(who, &proof_id, "attendance_evidence").await,
                    "42501",
                );
            }
            assert_rejected_code(
                download_evidence(&client, &proof_id, "resource").await,
                "42501",
            );
            assert_rejected_code(
                download_evidence(&client, &staged_version_id, "attendance_evidence").await,
                "42501",
            );
            assert_eq!(
                upload_status(&learner, &staged, &session, "academy_attendance_upload_status")
                    .await?,
                Value::Null
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_resources where version_id={}",
                    q(&staged_version_id),
                ))
                .await?,
                "0"
            );
            assert_rejected_code(
                db.sql(&format!(
                    "update public.documents set deleted_at=now() where id={}",
                    q(&staged_document_id),
                ))
                .await,
                "23503",
            );

            assert_rejected_code(
                save(
                    &teacher,
                    "present",
                    0,
                    SaveOptions {
                        target: &outside,
                        ..SaveOptions::defaults(&session, &learner)
                    },
                )
                .await,
                "42501",
            );
            let initial = save(
                &teacher,
                "present",
                0,
                SaveOptions {
                    note: "Fictional private comment",
                    arrival: "now()-interval '90 minutes'",
                    ..SaveOptions::defaults(&session, &learner)
                },
            )
            .await?;
            assert_eq!(
                initial,
                json!({ "status": "present", "version": 1, "minutes": 30 })
            );

            let course_totals = summary(&client, &run).await?;
            assert_eq!(course_totals["course_count"], 1);
            assert_eq!(
                course_totals["rows"]
                    .as_array()
                    .and_then(|rows| rows.iter().find(|r| r["user_id"].as_str() == Some(&learner)))
                    .map(|r| &r["present"]),
                Some(&json!(1))
            );
            assert_eq!(summary(&teacher, &run).await?, course_totals);
            assert_eq!(summary(&manager, &run).await?, course_totals);
            assert_rejected_code(summary(&learner, &run).await, "42501");
            assert_rejected_code(summary(&foreign_client, &run).await, "42501");

            let initial_report = report(&client, &session).await?;
            let registered = register(&teacher, &session, &run, "POST").await?;
            assert_eq!(report(&teacher, &session).await?, initial_report);
            assert_rejected_code(
                db.actor(
                    &teacher,
                    &format!(
                        "{}select public.course_document_access('attendance_session',{})",
                        gate("course_document_access", "POST"),
                        q(&session),
                    ),
                )
                .await,
                "42501",
            );
            assert_eq!(initial_report["report_scope"], "session");
            assert_eq!(initial_report["id"], run);
            assert_eq!(initial_report["time_zone"], "Australia/Brisbane");
            assert_eq!(
                initial_report["sessions"],
                json!([{
                    "id": session,
                    "starts_at": registered["starts_at"],
                    "ends_at": registered["ends_at"],
                }])
            );
            let expected_roster: Vec<Value> = registered["rows"]
                .as_array()
                .expect("registered rows")
                .iter()
                .map(|entry| {
                    let minutes = if entry["status"].as_str() == Some("present") {
                        json!(30)
                    } else {
                        Value::Null
                    };
                    json!({
                        "user_id": entry["user_id"],
                        "name": entry["name"],
                        "sessions": [{
                            "session_id": session,
                            "status": entry["status"],
                            "arrival_at": entry["arrival_at"],
                            "departure_at": entry["departure_at"],
                            "minutes": minutes,
                        }],
                    })
                })
                .collect();
            assert_eq!(initial_report["roster"], Value::Array(expected_roster));
            let initial_report_json = serde_json::to_string(&initial_report)?;
            for forbidden in [
                "Fictional private comment",
                "private attendance.pdf",
                "staff_note",
                "object_path",
            ] {
                assert!(
                    !initial_report_json.contains(forbidden),
                    "initialReport leaked {forbidden}: {initial_report_json}"
                );
            }
            let future_report = report(&teacher, &future).await?;
            let future_statuses: Vec<Value> = future_report["roster"]
                .as_array()
                .expect("future report roster")
                .iter()
                .map(|entry| entry["sessions"][0]["status"].clone())
                .collect();
            assert_eq!(future_statuses, vec![Value::Null, Value::Null]);

            assert_rejected_code(
                save(&client, "absent", 1, SaveOptions::defaults(&session, &learner)).await,
                "22023",
            );
            assert_rejected_code(
                save(&client, "absent", 0, SaveOptions::defaults(&session, &learner)).await,
                "PT409",
            );

            let (attempt_client, attempt_manager) = tokio::join!(
                save(
                    &client,
                    "excused",
                    1,
                    SaveOptions {
                        reason: "Scanned instructor correction",
                        ..SaveOptions::defaults(&session, &learner)
                    },
                ),
                save(
                    &manager,
                    "present",
                    1,
                    SaveOptions {
                        reason: "Manual manager correction",
                        ..SaveOptions::defaults(&session, &learner)
                    },
                ),
            );
            let attempts = [attempt_client, attempt_manager];
            assert_eq!(attempts.iter().filter(|r| r.is_ok()).count(), 1);
            let rejected = attempts
                .into_iter()
                .find_map(Result::err)
                .expect("one concurrent save must fail");
            assert!(rejected.matches("PT409"), "expected PT409, got {rejected}");

            let committed = register(&manager, &session, &run, "POST").await?;
            assert_eq!(find_row(&committed, &learner)["version"], 2);
            assert_eq!(find_row(&committed, &peer)["version"], 0);
            assert_eq!(
                committed["history"].as_array().map(Vec::len),
                Some(2)
            );
            assert_eq!(
                committed["history"][1]["new_state"]["staff_note"],
                "Fictional private comment"
            );

            let learner_workspace = db
                .actor_json(
                    &learner,
                    &format!(
                        "{}select public.course_workspace({})",
                        gate("course_workspace", "POST"),
                        q(&run),
                    ),
                )
                .await?;
            assert_eq!(learner_workspace["roster"], json!([]));
            assert_eq!(learner_workspace["attendance_history"], json!([]));
            assert_eq!(
                learner_workspace["sessions"]
                    .as_array()
                    .and_then(|items| items.iter().find(|item| item["id"].as_str() == Some(&session)))
                    .map(|item| &item["version"]),
                Some(&json!(2))
            );
            let learner_workspace_json = serde_json::to_string(&learner_workspace)?;
            for forbidden in [
                "private comment",
                "Scanned instructor correction",
                "Manual manager correction",
                "Fictional other learner",
            ] {
                assert!(
                    !learner_workspace_json.contains(forbidden),
                    "learnerWorkspace leaked {forbidden}: {learner_workspace_json}"
                );
            }

            let mut batch = vec![imported_entry(&learner, 2), imported_entry(&peer, 0)];
            batch.sort_by(|left, right| {
                left["user_id"]
                    .as_str()
                    .cmp(&right["user_id"].as_str())
            });
            assert_rejected_code(
                import_rows(
                    &teacher,
                    &[batch[0].clone(), batch[0].clone()],
                    &session,
                    &run,
                )
                .await,
                "22023",
            );
            assert_rejected_code(
                import_rows(
                    &teacher,
                    &[batch[0].clone(), imported_entry(&outside, 0)],
                    &session,
                    &run,
                )
                .await,
                "42501",
            );
            assert_rejected_code(
                import_rows(&teacher, &batch, &foreign_session, &run).await,
                "42501",
            );
            assert_rejected_code(
                import_rows(&client, &batch, &foreign_session, &foreign_run).await,
                "42501",
            );
            assert_rejected_code(
                import_rows(&learner, &batch, &session, &run).await,
                "42501",
            );
            // The first row sorts before the stale second row and must roll back with it.
            let mut stale_second = batch[1].clone();
            stale_second["expected_version"] =
                json!(stale_second["expected_version"].as_i64().unwrap_or(0) + 1);
            assert_rejected_code(
                import_rows(&teacher, &[batch[0].clone(), stale_second], &session, &run).await,
                "PT409",
            );
            assert_eq!(register(&manager, &session, &run, "POST").await?, committed);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events\n      where action='course.attendance_imported' and resource_id={}",
                    q(&session),
                ))
                .await?,
                "0"
            );
            assert_eq!(
                import_rows(&client, &batch, &session, &run).await?,
                json!({ "saved": 2 })
            );

            let retained_register = register(&manager, &session, &run, "POST").await?;
            assert_eq!(find_row(&retained_register, &learner)["version"], 3);
            assert_eq!(find_row(&retained_register, &peer)["version"], 1);
            assert_eq!(find_row(&retained_register, &learner)["status"], "excused");
            assert_eq!(
                find_row(&retained_register, &peer)["note"],
                "Fictional imported register entry"
            );
            assert_eq!(
                retained_register["history"].as_array().map(Vec::len),
                Some(4)
            );
            let retained_report = report(&manager, &session).await?;
            let retained_statuses: Vec<&Value> = retained_report["roster"]
                .as_array()
                .expect("retained report roster")
                .iter()
                .map(|entry| &entry["sessions"][0]["status"])
                .collect();
            assert_eq!(retained_statuses, vec![&json!("excused"), &json!("excused")]);
            let retained_report_json = serde_json::to_string(&retained_report)?;
            for forbidden in [
                "Fictional imported register entry",
                "Confirmed structured record",
            ] {
                assert!(
                    !retained_report_json.contains(forbidden),
                    "retainedReport leaked {forbidden}: {retained_report_json}"
                );
            }
            assert_rejected_code(
                import_rows(&teacher, &batch, &session, &run).await,
                "PT409",
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events\n      where action='course.attendance_imported' and actor_id={} and resource_id={}\n        and (details->>'saved')::integer=2",
                    q(&client),
                    q(&session),
                ))
                .await?,
                "1"
            );

            let learner_after_import = db
                .actor_json(
                    &learner,
                    &format!(
                        "{}select public.course_workspace({})",
                        gate("course_workspace", "POST"),
                        q(&run),
                    ),
                )
                .await?;
            assert_eq!(
                learner_after_import["sessions"]
                    .as_array()
                    .and_then(|items| items.iter().find(|item| item["id"].as_str() == Some(&session)))
                    .map(|item| &item["version"]),
                Some(&json!(3))
            );
            let learner_after_import_json = serde_json::to_string(&learner_after_import)?;
            for forbidden in [
                "Fictional imported register entry",
                "Confirmed structured record",
                "Fictional other learner",
            ] {
                assert!(
                    !learner_after_import_json.contains(forbidden),
                    "learnerAfterImport leaked {forbidden}: {learner_after_import_json}"
                );
            }

            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
                q(&client),
                q(&org),
            ))
            .await?;
            assert_rejected_code(register(&client, &session, &run, "POST").await, "42501");
            assert_rejected_code(report(&client, &session).await, "42501");
            assert_rejected_code(
                download_evidence(&client, &proof_id, "attendance_evidence").await,
                "42501",
            );
            assert_rejected_code(
                import_rows(&client, &batch, &session, &run).await,
                "42501",
            );
            assert_rejected_code(
                save(
                    &client,
                    "excused",
                    2,
                    SaveOptions {
                        reason: "Revoked contact",
                        ..SaveOptions::defaults(&session, &learner)
                    },
                )
                .await,
                "42501",
            );

            let claim_id = assignment["claim_id"].as_str().expect("assignment claim_id");
            db.actor(
                &manager,
                &format!(
                    "{}select public.academy_release_course_instructor({},{},'Fictional teaching change',{})",
                    gate("academy_release_course_instructor", "POST"),
                    q(&run),
                    q(claim_id),
                    q(&random_uuid()),
                ),
            )
            .await?;
            assert_rejected_code(register(&teacher, &session, &run, "POST").await, "42501");
            assert_rejected_code(report(&teacher, &session).await, "42501");
            assert_rejected_code(
                download_evidence(&teacher, &proof_id, "attendance_evidence").await,
                "42501",
            );
            assert_rejected_code(
                import_rows(&teacher, &batch, &session, &run).await,
                "42501",
            );
            assert_rejected_code(
                save(
                    &teacher,
                    "present",
                    2,
                    SaveOptions {
                        reason: "Released teacher",
                        ..SaveOptions::defaults(&session, &learner)
                    },
                )
                .await,
                "42501",
            );

            let new_release = "cd".repeat(20);
            let mut renewed_1 = terms.clone();
            renewed_1.issued_at = date(-7)?;
            renewed_1.release_commit = new_release.clone();
            renew(renewed_1).await?;
            assert_rejected_code(register(&manager, &session, &run, "POST").await, "42501");
            set_profile(true, &new_release).await?;

            let mut renewed_2 = terms.clone();
            renewed_2.issued_at = date(-6)?;
            renewed_2.release_commit = new_release.clone();
            renewed_2.expires_at = date(-2)?;
            renew(renewed_2).await?;
            assert_eq!(
                register(&manager, &session, &run, "POST").await?,
                retained_register
            );
            assert_eq!(report(&manager, &session).await?, retained_report);
            assert_eq!(
                download_evidence(&manager, &proof_id, "attendance_evidence").await?["id"],
                staged["version_id"]
            );
            assert_rejected_code(
                reservation(&manager, &session, &random_uuid(), &sha).await,
                "42501",
            );
            assert_rejected_code(
                attach(&manager, &staged_version_id, &session, &run).await,
                "42501",
            );
            assert_rejected_code(report(&learner, &session).await, "42501");
            assert_rejected_code(
                import_rows(&manager, &batch, &session, &run).await,
                "42501",
            );
            assert_rejected_code(
                db.actor(&manager, &import_sql(&batch, &session, &run)?)
                    .await,
                "42501",
            );
            assert_rejected_code(
                save(
                    &manager,
                    "absent",
                    2,
                    SaveOptions {
                        reason: "Grace is read-only",
                        ..SaveOptions::defaults(&session, &learner)
                    },
                )
                .await,
                "42501",
            );
            assert_rejected_code(
                db.actor(
                    &manager,
                    &save_sql(
                        "absent",
                        2,
                        SaveOptions {
                            reason: "Grace is read-only",
                            ..SaveOptions::defaults(&session, &learner)
                        },
                    ),
                )
                .await,
                "42501",
            );

            let mut renewed_3 = terms.clone();
            renewed_3.issued_at = date(-5)?;
            renewed_3.release_commit = new_release;
            renewed_3.expires_at = date(-2)?;
            renewed_3.grace_until = date(-1)?;
            renew(renewed_3).await?;
            assert_rejected_code(register(&manager, &session, &run, "POST").await, "42501");
            assert_rejected_code(report(&manager, &session).await, "42501");
            assert_rejected_code(
                download_evidence(&manager, &proof_id, "attendance_evidence").await,
                "42501",
            );
            assert_rejected_code(
                import_rows(&manager, &batch, &session, &run).await,
                "42501",
            );
            assert_rejected_code(
                save(
                    &manager,
                    "present",
                    2,
                    SaveOptions {
                        reason: "Licence expired",
                        ..SaveOptions::defaults(&session, &learner)
                    },
                )
                .await,
                "42501",
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_attendance_audit where session_id={}",
                    q(&session),
                ))
                .await?,
                "4"
            );
            println!(
                "PASS {edition} exact register roles, private learner, single winning correction, atomic import, scanned evidence, licence grace and retained audits"
            );
            Ok(())
        })
        .await
        .expect("db_academy_attendance failed");
    }
}
