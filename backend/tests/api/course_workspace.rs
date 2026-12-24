//! Ported from `scripts/course-workspace-api-check.mjs` and
//! `scripts/testing/private-course-submission-check.mjs`.
//! Actual Auth/password-only authentication/REST/file format validation/Storage/Edge course and completion flows.

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue, ORIGIN};
use serde_json::{Map, Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::sleep;

use crate::qa;
use crate::qa::api::{
    ApiFixture, ApiResponse, TestActor, checked, eventually, multipart_body, subscribe_to_room,
    test_actor_headers, with_api_fixture,
};
use crate::qa::contracts::{documented_rpc, portal_json_response};
use crate::qa::db::q;
use crate::qa::util::{load_env_file, random_uuid, test_workspace_root};

fn resolve_course_origin(fixture: &ApiFixture) -> String {
    let from_env = std::env::var("E2E_BASE_URL")
        .ok()
        .or_else(|| std::env::var("PORTAL_APP_ORIGIN").ok())
        .filter(|s| !s.trim().is_empty());
    let raw = from_env.or_else(|| {
        let env_path = test_workspace_root().join(".env.test.local");
        load_env_file(&env_path).ok().and_then(|map| {
            map.get("E2E_BASE_URL")
                .or_else(|| map.get("PORTAL_APP_ORIGIN"))
                .cloned()
                .filter(|s| !s.trim().is_empty())
        })
    });
    if let Some(candidate) = raw
        && let Ok(parsed) = reqwest::Url::parse(&candidate)
    {
        return parsed.origin().ascii_serialization();
    }
    fixture.recovery_endpoints.app_origin.clone()
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_else(|| panic!("missing or non-UTF8 header {name}"))
}

fn is_plain_text_content_type(ct: &str) -> bool {
    let lower = ct.to_ascii_lowercase();
    lower == "text/plain" || lower.starts_with("text/plain;")
}

fn assert_problem(headers: &HeaderMap, body: &Value, expected_status: u16, expected_error: &str) {
    assert_eq!(
        header_str(headers, "content-type"),
        "application/problem+json"
    );
    assert_eq!(body["error"], expected_error);
    assert_eq!(body["status"], expected_status);
    assert!(
        body["detail"].as_str().is_some_and(|d| !d.is_empty()),
        "expected non-empty RFC 9457 detail in {body}"
    );
    assert!(
        body["type"]
            .as_str()
            .is_some_and(|t| t.starts_with("urn:luminovia:problem:")),
        "expected RFC 9457 problem type in {body}"
    );
}

async fn set_premium(
    admin: &TestActor,
    organisation: &str,
    enabled: bool,
    version: i64,
) -> Result<(), qa::QaError> {
    let result = checked(
        admin
            .client
            .rpc(
                "set_company_premium",
                json!({
                    "p_organisation_id": organisation,
                    "p_enabled": enabled,
                    "p_expected_version": version,
                    "p_request_id": random_uuid(),
                }),
            )
            .await?,
        "set_company_premium",
    )?;
    assert_eq!(
        result,
        json!({ "status": "updated", "enabled": enabled, "version": version + 1 })
    );
    Ok(())
}

async fn accept_company_link(
    requester: &TestActor,
    learner: &TestActor,
    lv_id: &str,
    organisation: &str,
) -> Result<(), qa::QaError> {
    checked(
        requester
            .client
            .rpc(
                "request_company_participant_link",
                json!({
                    "p_organisation_id": organisation,
                    "p_luminovia_user_id": lv_id,
                    "p_request_id": random_uuid(),
                }),
            )
            .await?,
        "request_company_participant_link",
    )?;
    let invitations = checked(
        learner
            .client
            .rpc_empty("my_company_participant_invitations")
            .await?,
        "my_company_participant_invitations",
    )?;
    let invitation = invitations
        .as_array()
        .expect("invitations array")
        .iter()
        .find(|entry| entry.get("organisation_id").and_then(Value::as_str) == Some(organisation))
        .expect("matching company participant invitation");
    checked(
        learner
            .client
            .rpc(
                "accept_company_participant_invitation",
                json!({
                    "p_organisation_id": organisation,
                    "p_expected_version": invitation["version"],
                    "p_request_id": random_uuid(),
                }),
            )
            .await?,
        "accept_company_participant_invitation",
    )?;
    Ok(())
}

async fn action(
    who: &TestActor,
    run: &str,
    name: &str,
    payload: Value,
    version: i64,
) -> Result<Value, qa::QaError> {
    checked(
        who.client
            .rpc(
                "course_workspace_action",
                json!({
                    "p_run_id": run,
                    "p_action": name,
                    "p_payload": payload,
                    "p_expected_version": version,
                }),
            )
            .await?,
        &format!("course_workspace_action {name}"),
    )
}

async fn workspace(who: &TestActor, run: &str) -> Result<Value, qa::QaError> {
    checked(
        who.client
            .rpc("course_workspace", json!({ "p_run_id": run }))
            .await?,
        "course_workspace",
    )
}

async fn upload_file(
    who: &TestActor,
    origin: &str,
    relative_path: &str,
    fields: &[(&str, &str)],
    filename: &str,
    content_type: &str,
    bytes: &[u8],
) -> Result<(u16, Value), qa::QaError> {
    let boundary = format!("----qa-course-{}", random_uuid());
    let body_bytes = multipart_body(
        &boundary,
        fields,
        &[("file", filename, content_type, bytes)],
    );
    let mut headers = test_actor_headers(who, origin)?;
    let ct = format!("multipart/form-data; boundary={boundary}");
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&ct).map_err(|e| qa::QaError::new(format!("Invalid header: {e}")))?,
    );
    let (status, _resp_headers, resp_bytes) = who
        .client
        .request_raw(Method::POST, relative_path, headers, Some(body_bytes))
        .await?;
    let parsed: Value = serde_json::from_slice(&resp_bytes)?;
    Ok((status, parsed))
}

async fn download(
    who: &TestActor,
    origin: &str,
    kind: &str,
    id: &str,
    options: Value,
) -> Result<(u16, HeaderMap, Vec<u8>), qa::QaError> {
    download_with_origin(who, origin, kind, id, options).await
}

async fn download_with_origin(
    who: &TestActor,
    origin: &str,
    kind: &str,
    id: &str,
    options: Value,
) -> Result<(u16, HeaderMap, Vec<u8>), qa::QaError> {
    let mut map = match options {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    map.insert("kind".to_owned(), json!(kind));
    map.insert("id".to_owned(), json!(id));
    let mut headers = test_actor_headers(who, origin)?;
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let body = serde_json::to_vec(&Value::Object(map))?;
    who.client
        .request_raw(
            Method::POST,
            "/functions/v1/course-documents",
            headers,
            Some(body),
        )
        .await
}

/// Actors that take part in the private course submission check.
struct SubmissionActors<'a> {
    admin: &'a TestActor,
    teacher: &'a TestActor,
    learner: &'a TestActor,
    client: &'a TestActor,
    peer: &'a TestActor,
}

/// Ported from `scripts/testing/private-course-submission-check.mjs`.
async fn check_private_course_submissions(
    actors: SubmissionActors<'_>,
    run: &str,
    other_run: &str,
    origin: &str,
    bytes: &[u8],
) -> Result<(), qa::QaError> {
    let SubmissionActors {
        admin,
        teacher,
        learner,
        client,
        peer,
    } = actors;
    let submission_list = |who: &TestActor| {
        let client_ref = who.client.clone();
        let run_id = run.to_owned();
        async move {
            checked(
                client_ref
                    .rpc("course_submissions", json!({ "p_run_id": run_id }))
                    .await?,
                "course_submissions",
            )
        }
    };
    let upload_submission = |client_id: &str| {
        let learner_ref = learner.clone();
        let origin_ref = origin.to_owned();
        let run_id = run.to_owned();
        let cid = client_id.to_owned();
        async move {
            upload_file(
                &learner_ref,
                &origin_ref,
                "/functions/v1/files?mode=course-submission",
                &[("course_run_id", &run_id), ("client_id", &cid)],
                "Fictional-lab-submission.txt",
                "text/plain",
                bytes,
            )
            .await
        }
    };
    let learner_status = |p_status: &str| {
        let admin_client = admin.client.clone();
        let run_id = run.to_owned();
        let learner_id = learner.id.clone();
        let status_owned = p_status.to_owned();
        async move {
            checked(
                admin_client
                    .rpc(
                        "manage_course_enrolment",
                        json!({
                            "p_course_run_id": run_id,
                            "p_user_id": learner_id,
                            "p_status": status_owned,
                        }),
                    )
                    .await?,
                "manage_course_enrolment",
            )
        }
    };

    let submission_key = random_uuid();
    assert_eq!(submission_list(learner).await?["enabled"], false);
    assert_eq!(upload_submission(&submission_key).await?.0, 403);
    checked(
        client
            .client
            .rpc(
                "set_course_submissions",
                json!({ "p_run_id": run, "p_enabled": true }),
            )
            .await?,
        "set_course_submissions true",
    )?;
    assert_eq!(
        upload_submission(&submission_key).await?.0,
        403,
        "Completed learners cannot submit new files"
    );
    learner_status("enrolled").await?;

    let (submitted_status, receipt) = upload_submission(&submission_key).await?;
    assert_eq!(submitted_status, 200, "{receipt}");
    portal_json_response("/functions/v1/files", submitted_status, &receipt)?;
    let submitted_document = &receipt["document"];
    assert_eq!(submitted_document["kind"], "participant_submission");
    assert_eq!(submitted_document["status"], "clean");
    let submitted_version = submitted_document["current_version_id"]
        .as_str()
        .expect("submitted_version")
        .to_owned();

    let (repeated_status, repeated_json) = upload_submission(&submission_key).await?;
    assert_eq!(repeated_status, 200);
    assert_eq!(
        repeated_json["document"]["current_version_id"],
        submitted_version
    );

    for reader in [learner, teacher, client, admin] {
        let list_res = submission_list(reader).await?;
        let entries = list_res["entries"].as_array().expect("entries array");
        let version_ids: Vec<&str> = entries
            .iter()
            .filter_map(|e| e.get("version_id").and_then(Value::as_str))
            .collect();
        assert_eq!(version_ids, vec![submitted_version.as_str()]);
        let (dl_status, _dl_headers, dl_bytes) = download(
            reader,
            origin,
            "participant_submission",
            run,
            json!({ "version_id": submitted_version }),
        )
        .await?;
        assert_eq!(dl_status, 200);
        assert_eq!(dl_bytes.as_slice(), bytes);
    }

    assert_eq!(
        download(
            peer,
            origin,
            "participant_submission",
            run,
            json!({ "version_id": submitted_version }),
        )
        .await?
        .0,
        403
    );
    assert_eq!(
        download(
            teacher,
            origin,
            "participant_submission",
            other_run,
            json!({ "version_id": submitted_version }),
        )
        .await?
        .0,
        403
    );

    let mut ord_headers = test_actor_headers(admin, origin)?;
    ord_headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let ordinary_body = serde_json::to_vec(&json!({
        "action": "download",
        "id": submitted_document["id"],
        "version_id": submitted_version,
    }))?;
    let (ordinary_status, _, _) = admin
        .client
        .request_raw(
            Method::POST,
            "/functions/v1/files",
            ord_headers,
            Some(ordinary_body),
        )
        .await?;
    assert_eq!(ordinary_status, 403);

    checked(
        learner
            .client
            .rpc(
                "withdraw_course_submission",
                json!({ "p_run_id": run, "p_version_id": submitted_version }),
            )
            .await?,
        "withdraw_course_submission",
    )?;
    assert_eq!(submission_list(teacher).await?["entries"], json!([]));
    assert_eq!(
        download(
            teacher,
            origin,
            "participant_submission",
            run,
            json!({ "version_id": submitted_version }),
        )
        .await?
        .0,
        403
    );
    checked(
        client
            .client
            .rpc(
                "set_course_submissions",
                json!({ "p_run_id": run, "p_enabled": false }),
            )
            .await?,
        "set_course_submissions false",
    )?;
    learner_status("completed").await?;
    Ok(())
}

async fn open_room(admin: &TestActor, title: &str, job_id: &str) -> Result<String, qa::QaError> {
    let val = checked(
        admin
            .client
            .rpc(
                "create_chat_group",
                json!({
                    "p_title": title,
                    "p_member_ids": [],
                    "p_kind": "participant_course",
                    "p_job_id": job_id,
                }),
            )
            .await?,
        "Open an actual Premium participant room",
    )?;
    val.as_str()
        .map(str::to_owned)
        .ok_or_else(|| qa::QaError::new("create_chat_group must return room UUID"))
}

async fn send_chat(
    who: &TestActor,
    room_id: &str,
    body: &str,
) -> Result<ApiResponse<Value>, qa::QaError> {
    who.client
        .rpc(
            "send_course_chat_message",
            json!({
                "p_room_id": room_id,
                "p_body": body,
                "p_client_id": random_uuid(),
            }),
        )
        .await
}

async fn chat_history(
    learner: &TestActor,
    room_id: &str,
) -> Result<ApiResponse<Value>, qa::QaError> {
    learner
        .client
        .rpc("course_chat_messages", json!({ "p_room_id": room_id }))
        .await
}

async fn write_evaluation(
    who: &TestActor,
    run: &str,
    role: &str,
    kind: &str,
    subject: &str,
    score: i64,
    comment: &str,
) -> Result<Value, qa::QaError> {
    documented_rpc(
        &who.client,
        "save_course_evaluation",
        json!({
            "p_run_id": run,
            "p_rater_role": role,
            "p_subject_kind": kind,
            "p_subject_id": subject,
            "p_score": score,
            "p_comment": comment,
            "p_expected_version": 0,
        }),
        200,
        None,
    )
    .await
}

#[tokio::test]
async fn api_course_workspace() {
    if !qa::require_portal_test_mode("api_course_workspace") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let admin = fixture.actor("course-workspace-admin", "admin").await?;
        let teacher = fixture.actor("course-workspace-teacher", "lecturer").await?;
        let learner = fixture
            .actor("course-workspace-learner", "participant")
            .await?;
        let peer = fixture.actor("course-workspace-peer", "lecturer").await?;
        let client = fixture.actor("course-workspace-client", "client").await?;
        fixture.password_only(&admin.client).await?;
        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "display_name": "Fictional Müller Μαρία Мария" }))
                .eq("id", &learner.id)
                .execute()
                .await?,
            "Update learner Unicode display_name",
        )?;

        let org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let session = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let contact = random_uuid();
        let other_org = random_uuid();
        let other_run = random_uuid();
        let other_job = random_uuid();
        let organisations = [org.as_str(), other_org.as_str()]
            .map(q)
            .join(",");
        let runs = [run.as_str(), other_run.as_str()].map(q).join(",");
        let room_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let other_room_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let users = vec![
            admin.id.clone(),
            teacher.id.clone(),
            learner.id.clone(),
            peer.id.clone(),
            client.id.clone(),
        ];

        {
            let cleanup_fixture = Arc::clone(&fixture);
            let cleanup_users = users.clone();
            let cleanup_room = Arc::clone(&room_slot);
            let cleanup_other_room = Arc::clone(&other_room_slot);
            let cleanup_run = run.clone();
            let cleanup_session = session.clone();
            let cleanup_claim = claim.clone();
            let cleanup_job = job.clone();
            let cleanup_other_job = other_job.clone();
            let cleanup_template = template.clone();
            let cleanup_org = org.clone();
            let cleanup_organisations = organisations.clone();
            let cleanup_runs = runs.clone();
            fixture.defer(async move {
                let rooms_vec: Vec<String> = {
                    let r1 = cleanup_room.lock().expect("room mutex").clone();
                    let r2 = cleanup_other_room.lock().expect("other_room mutex").clone();
                    [r1, r2].into_iter().flatten().collect()
                };
                let rooms_sql = rooms_vec
                    .iter()
                    .map(|r| q(r))
                    .collect::<Vec<_>>()
                    .join(",");
                if !rooms_sql.is_empty() {
                    cleanup_fixture
                        .sql(&format!(
                            "delete from public.messages where room_id in ({rooms_sql});\n\
                             delete from public.chat_members where room_id in ({rooms_sql});"
                        ))
                        .await?;
                }
                cleanup_fixture
                    .sql(&format!(
                        "delete from private.course_resources where run_id = {};",
                        q(&cleanup_run)
                    ))
                    .await?;

                let service = &cleanup_fixture.service;
                let user_refs: Vec<&str> = cleanup_users.iter().map(String::as_str).collect();
                let uploads = checked(
                    service
                        .from("documents")
                        .select("id")
                        .in_list("owner_id", &user_refs)
                        .execute()
                        .await?,
                    "Read only documents owned by the course fixture",
                )?;
                for document in uploads.as_array().into_iter().flatten() {
                    let doc_id = document["id"].as_str().expect("document id");
                    let versions = checked(
                        service
                            .from("document_versions")
                            .select("object_path")
                            .eq("document_id", doc_id)
                            .execute()
                            .await?,
                        "Read document versions for cleanup",
                    )?;
                    let paths: Vec<String> = versions
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| {
                                    v.get("object_path")
                                        .and_then(Value::as_str)
                                        .map(str::to_owned)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if !paths.is_empty() {
                        let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                        checked(
                            service.storage_remove("portal-clean", &path_refs).await?,
                            "Remove portal-clean objects",
                        )?;
                        checked(
                            service
                                .storage_remove("portal-quarantine", &path_refs)
                                .await?,
                            "Remove portal-quarantine objects",
                        )?;
                    }
                    checked(
                        service
                            .from("documents")
                            .update(json!({ "current_version_id": Value::Null }))
                            .eq("id", doc_id)
                            .execute()
                            .await?,
                        "Clear document current_version_id",
                    )?;
                    checked(
                        service
                            .from("document_versions")
                            .delete()
                            .eq("document_id", doc_id)
                            .execute()
                            .await?,
                        "Delete document_versions",
                    )?;
                    checked(
                        service
                            .from("documents")
                            .delete()
                            .eq("id", doc_id)
                            .execute()
                            .await?,
                        "Delete document",
                    )?;
                }

                if !rooms_sql.is_empty() {
                    cleanup_fixture
                        .sql(&format!(
                            "delete from public.chat_rooms where id in ({rooms_sql});"
                        ))
                        .await?;
                }
                let users_q = cleanup_users
                    .iter()
                    .map(|u| q(u))
                    .collect::<Vec<_>>()
                    .join(",");
                cleanup_fixture
                    .sql(&format!(
                        "delete
           from private.company_premium_commands
           where organisation_id in ({cleanup_organisations});
          delete
          from private.company_premium_settings
          where organisation_id in ({cleanup_organisations});
          delete
          from private.company_premium_audit
          where organisation_id in ({cleanup_organisations});
          delete
          from private.course_completion_records
          where run_id = {run_q};
          delete
          from private.course_quiz_attempts
          where run_id = {run_q};
          delete
          from private.course_quiz_versions
          where run_id = {run_q};
          delete
          from private.course_quizzes
          where run_id = {run_q};
          delete
          from private.course_attendance_audit
          where session_id = {sess_q};
          delete
          from private.course_attendance
          where session_id = {sess_q};
          delete
          from public.course_enrolments
          where course_run_id in ({cleanup_runs});
          delete
          from public.notifications
          where user_id in ({users_q});
          delete
          from public.assignment_sessions
          where claim_id = {claim_q};
          delete
          from public.job_claims
          where id = {claim_q};
          delete
          from public.jobs
          where id in ({job_q}, {other_job_q});
          delete
          from public.course_sessions
          where course_run_id = {run_q};
          delete
          from public.course_runs
          where id in ({cleanup_runs});
          delete
          from public.course_templates
          where id = {tmpl_q};
          delete
          from public.client_organisation_memberships
          where organisation_id = {org_q};
          delete
          from public.organisation_contacts
          where organisation_id = {org_q};
          delete
          from public.organisations
          where id in ({cleanup_organisations});",
                        run_q = q(&cleanup_run),
                        sess_q = q(&cleanup_session),
                        claim_q = q(&cleanup_claim),
                        job_q = q(&cleanup_job),
                        other_job_q = q(&cleanup_other_job),
                        tmpl_q = q(&cleanup_template),
                        org_q = q(&cleanup_org),
                    ))
                    .await?;
                Ok(())
            });
        }

        fixture
            .sql(&format!(
                "insert into public.organisations(id, name)
             values ({org_q}, 'Fictional workspace academy');
            insert into public.organisation_contacts(id, organisation_id, name, email, phone, notes)
            values ({contact_q}, {org_q}, 'Agreed course contact', 'course@example.invalid', '+49 40 123', 'Private customer note');
            insert into public.course_templates(id, title)
            values ({tmpl_q}, 'Fictional Linux completion');
            insert into public.course_runs(id, template_id, organisation_id, time_zone, venue)
            values ({run_q}, {tmpl_q}, {org_q}, 'Europe/Berlin', 'https://example.invalid/teaching');
            insert into public.course_sessions(id, course_run_id, starts_at, ends_at)
            values ({sess_q}, {run_q}, now() - interval '2 days 1 hour', now() - interval '2 days');
            insert into public.jobs(id, course_run_id, title, customer_name, delivery_type, status, amount, currency, rate_unit, total_amount, terms)
            values ({job_q}, {run_q}, 'Fictional workspace job', 'Fictional workspace academy', 'online', 'filled', 100, 'EUR', 'fixed_total', 100, 'Fictional accepted terms');
            insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, amount, currency, rate_unit, total_amount, terms, terms_version)
            values ({claim_q}, {job_q}, {teacher_q}, {idem_q}, 100, 'EUR', 'fixed_total', 100, 'Fictional accepted terms', 1);
            insert into public.assignment_sessions(claim_id, lecturer_id, starts_at, ends_at)
            select {claim_q}, {teacher_q}, starts_at, ends_at
            from public.course_sessions where id = {sess_q};",
                org_q = q(&org),
                contact_q = q(&contact),
                tmpl_q = q(&template),
                run_q = q(&run),
                sess_q = q(&session),
                job_q = q(&job),
                claim_q = q(&claim),
                teacher_q = q(&teacher.id),
                idem_q = q(&random_uuid()),
            ))
            .await?;

        set_premium(&admin, &org, true, 0).await?;
        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": client.id,
                        "p_organisation_id": org,
                        "p_remove": false,
                    }),
                )
                .await?,
            "manage_client_organisation",
        )?;

        let learner_reference = checked(
            fixture
                .service
                .from("profiles")
                .select("luminovia_user_id")
                .eq("id", &learner.id)
                .single()
                .execute()
                .await?,
            "Read learner luminovia_user_id",
        )?;
        let lv_id = learner_reference["luminovia_user_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| qa::QaError::new("learner must have luminovia_user_id"))?
            .to_owned();

        accept_company_link(&client, &learner, &lv_id, &org).await?;
        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": run,
                        "p_user_id": learner.id,
                        "p_status": "completed",
                    }),
                )
                .await?,
            "manage_course_enrolment completed",
        )?;

        let item = action(
            &admin,
            &run,
            "preparation_create",
            json!({
                "label": "Prepare lab accounts",
                "client_visible": true,
            }),
            0,
        )
        .await?["id"]
            .as_str()
            .expect("preparation item id")
            .to_owned();
        action(
            &teacher,
            &run,
            "preparation_toggle",
            json!({ "id": item, "done": true }),
            1,
        )
        .await?;
        assert_eq!(
            workspace(&client, &run).await?["preparation"][0]["done"],
            true
        );

        action(
            &admin,
            &run,
            "contact_select",
            json!({ "contact_id": contact }),
            0,
        )
        .await?;
        let learner_ws_contact = workspace(&learner, &run).await?;
        assert_eq!(
            learner_ws_contact["contact"]["email"],
            "course@example.invalid"
        );
        assert!(
            !learner_ws_contact["contact"]
                .to_string()
                .contains("notes")
        );

        let bytes = b"Fictional agreed course material with a supported PDF signature.";
        let origin = resolve_course_origin(&fixture);

        let material_client_id = random_uuid();
        let (uploaded_status, uploaded_body) = upload_file(
            &admin,
            &origin,
            "/functions/v1/files",
            &[
                ("scope", "personal"),
                ("kind", "material"),
                ("client_id", &material_client_id),
            ],
            "Agreed-course-material.txt",
            "text/plain",
            bytes,
        )
        .await?;
        assert_eq!(uploaded_status, 200);
        portal_json_response("/functions/v1/files", uploaded_status, &uploaded_body)?;
        let document = &uploaded_body["document"];
        assert_eq!(document["status"], "clean");

        let resource = action(
            &admin,
            &run,
            "resource_share",
            json!({
                "version_id": document["current_version_id"],
                "audience": "participants",
                "category": "material",
            }),
            0,
        )
        .await?["id"]
            .as_str()
            .expect("resource id")
            .to_owned();

        check_private_course_submissions(SubmissionActors { admin: &admin, teacher: &teacher, learner: &learner, client: &client, peer: &peer }, &run, &other_run, &origin, bytes)
        .await?;

        let (mat_status, mat_headers, mat_bytes) =
            download(&learner, &origin, "resource", &resource, json!({})).await?;
        assert_eq!(mat_status, 200);
        assert_eq!(
            header_str(&mat_headers, "cache-control"),
            "no-store, private"
        );
        assert_eq!(header_str(&mat_headers, "x-content-type-options"), "nosniff");
        assert!(header_str(&mat_headers, "content-disposition").starts_with("attachment;"));
        assert!(is_plain_text_content_type(header_str(
            &mat_headers,
            "content-type"
        )));
        assert_eq!(mat_bytes.as_slice(), bytes);

        let mut untrusted_headers = test_actor_headers(&learner, &origin)?;
        untrusted_headers.insert(
            ORIGIN,
            HeaderValue::from_static("https://untrusted.example.invalid"),
        );
        untrusted_headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let untrusted_body = serde_json::to_vec(&json!({ "kind": "resource", "id": resource }))?;
        let (origin_denial_status, origin_denial_headers, origin_denial_bytes) = learner
            .client
            .request_raw(
                Method::POST,
                "/functions/v1/course-documents",
                untrusted_headers,
                Some(untrusted_body),
            )
            .await?;
        assert_eq!(origin_denial_status, 403);
        let origin_denial_json: Value = serde_json::from_slice(&origin_denial_bytes)?;
        portal_json_response(
            "/functions/v1/course-documents",
            origin_denial_status,
            &origin_denial_json,
        )?;
        assert_problem(
            &origin_denial_headers,
            &origin_denial_json,
            403,
            "origin_not_allowed",
        );

        let (client_denial_status, client_denial_headers, client_denial_bytes) =
            download(&client, &origin, "resource", &resource, json!({})).await?;
        assert_eq!(client_denial_status, 403);
        let client_denial_json: Value = serde_json::from_slice(&client_denial_bytes)?;
        portal_json_response(
            "/functions/v1/course-documents",
            client_denial_status,
            &client_denial_json,
        )?;
        assert_problem(
            &client_denial_headers,
            &client_denial_json,
            403,
            "document_unavailable",
        );

        assert_eq!(
            download(
                &learner,
                &origin,
                "resource",
                &resource,
                json!({ "unknown": true })
            )
            .await?
            .0,
            400
        );
        assert_eq!(
            download(&peer, &origin, "resource", &resource, json!({}))
                .await?
                .0,
            403
        );

        let replace_client_id = random_uuid();
        let doc_id = document["id"].as_str().expect("document id");
        let (replaced_status, _) = upload_file(
            &admin,
            &origin,
            "/functions/v1/files",
            &[
                ("scope", "personal"),
                ("kind", "material"),
                ("client_id", &replace_client_id),
                ("replace_id", doc_id),
            ],
            "Agreed-course-material.txt",
            "text/plain",
            b"A newer private draft has not been shared.",
        )
        .await?;
        assert_eq!(replaced_status, 200);

        let (still_status, _, still_bytes) =
            download(&learner, &origin, "resource", &resource, json!({})).await?;
        assert_eq!(still_status, 200);
        assert_eq!(still_bytes.as_slice(), bytes);

        let direct_document = learner
            .client
            .from("documents")
            .select("id")
            .eq("id", doc_id)
            .execute()
            .await?;
        assert_eq!(direct_document.status, 403);
        assert_eq!(direct_document.error_code(), Some("42501"));
        assert!(direct_document.data.is_none());

        action(
            &learner,
            &run,
            "resource_acknowledge",
            json!({ "id": resource }),
            0,
        )
        .await?;
        assert_eq!(
            workspace(&learner, &run).await?["resources"][0]["acknowledged"],
            true
        );

        action(
            &learner,
            &run,
            "notebook",
            json!({ "body": "Private learner preparation" }),
            0,
        )
        .await?;
        assert_eq!(workspace(&admin, &run).await?["notebook"]["body"], "");

        let question = action(
            &learner,
            &run,
            "question",
            json!({ "body": "Which permission protects a file?" }),
            0,
        )
        .await?["id"]
            .as_str()
            .expect("question id")
            .to_owned();
        action(
            &teacher,
            &run,
            "answer",
            json!({ "id": question, "answer": "Apply least privilege and ownership." }),
            1,
        )
        .await?;
        assert!(
            workspace(&learner, &run).await?["questions"][0]["answer"]
                .as_str()
                .is_some_and(|s| s.contains("ownership"))
        );

        assert_eq!(
            learner
                .client
                .rpc(
                    "course_workspace_action",
                    json!({
                        "p_run_id": run,
                        "p_action": "completion_issue",
                        "p_payload": {},
                        "p_expected_version": 0,
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        action(
            &teacher,
            &run,
            "attendance_verify",
            json!({
                "session_id": session,
                "user_id": learner.id,
                "state": "attended",
                "minutes": 60,
                "reason": "Verified against the fictional session register",
            }),
            0,
        )
        .await?;

        let attendance_scope = json!({ "p_run_id": run });
        for who in [&teacher, &client, &admin] {
            let totals = documented_rpc(
                &who.client,
                "course_attendance_summary",
                attendance_scope.clone(),
                200,
                None,
            )
            .await?;
            assert_eq!(totals["course_count"], 1);
            let row = totals["rows"]
                .as_array()
                .expect("attendance rows")
                .iter()
                .find(|r| r.get("user_id").and_then(Value::as_str) == Some(learner.id.as_str()));
            assert_eq!(row.and_then(|r| r.get("minutes")).and_then(Value::as_i64), Some(60));
        }
        documented_rpc(
            &learner.client,
            "course_attendance_summary",
            attendance_scope,
            403,
            Some("42501"),
        )
        .await?;

        action(
            &teacher,
            &run,
            "quiz_config",
            json!({
                "questions": [
                    { "prompt": "Read a directory?", "options": ["ls", "rm"], "correct": 0 },
                ],
                "pass_percent": 80,
                "max_attempts": 2,
                "published": true,
            }),
            0,
        )
        .await?;
        assert!(
            !workspace(&learner, &run).await?["quiz"]["questions"][0]
                .as_object()
                .expect("quiz question object")
                .contains_key("correct")
        );
        assert_eq!(
            action(
                &learner,
                &run,
                "quiz_attempt",
                json!({ "answers": [0], "request_id": random_uuid() }),
                1,
            )
            .await?["passed"],
            true
        );

        let completion = action(&learner, &run, "completion_issue", json!({}), 0)
            .await?["id"]
            .as_str()
            .expect("completion id")
            .to_owned();
        let (pdf_status, pdf_headers, pdf_bytes) =
            download(&learner, &origin, "completion", &completion, json!({})).await?;
        assert_eq!(pdf_status, 200);
        assert!(header_str(&pdf_headers, "content-type").contains("application/pdf"));
        assert!(header_str(&pdf_headers, "cache-control").contains("no-store"));
        assert_eq!(&pdf_bytes[..5], b"%PDF-");
        assert!(pdf_bytes.len() > 10000);

        let (_again_status, _again_headers, again_bytes) =
            download(&learner, &origin, "completion", &completion, json!({})).await?;
        assert_eq!(again_bytes, pdf_bytes);
        assert_eq!(
            download(&peer, &origin, "completion", &completion, json!({}))
                .await?
                .0,
            403
        );

        let (report_status, _, report_bytes) =
            download(&client, &origin, "attendance", &run, json!({})).await?;
        assert_eq!(report_status, 200);
        assert_eq!(&report_bytes[..5], b"%PDF-");

        action(
            &learner,
            &run,
            "feedback",
            json!({
                "rating": 5,
                "comment": "Fictional practical course feedback",
            }),
            0,
        )
        .await?;
        assert!(
            workspace(&teacher, &run).await?["feedback_summary"]["average"].is_null()
        );

        let evaluation_read = json!({ "p_run_id": run });
        let comment_read = json!({
            "p_run_id": run,
            "p_rater_role": "learner",
            "p_subject_kind": "lecturer",
            "p_subject_id": teacher.id,
        });
        let instructor_comment =
            "Fictional learner described the instructor's practical explanations.";
        assert_eq!(
            documented_rpc(
                &learner.client,
                "course_evaluations",
                evaluation_read.clone(),
                200,
                None,
            )
            .await?["targets"]
                .as_array()
                .expect("targets array")
                .len(),
            2
        );
        write_evaluation(
            &learner,
            &run,
            "learner",
            "lecturer",
            &teacher.id,
            5,
            instructor_comment,
        )
        .await?;
        write_evaluation(
            &learner,
            &run,
            "learner",
            "company",
            &org,
            4,
            "Fictional useful course organisation",
        )
        .await?;
        write_evaluation(
            &client,
            &run,
            "company",
            "lecturer",
            &teacher.id,
            4,
            "Fictional company teaching review",
        )
        .await?;
        write_evaluation(
            &teacher,
            &run,
            "lecturer",
            "course",
            &run,
            3,
            "Fictional moderate difficulty",
        )
        .await?;

        let evaluations = documented_rpc(
            &learner.client,
            "course_evaluations",
            evaluation_read.clone(),
            200,
            None,
        )
        .await?;
        assert_eq!(
            evaluations["mine"].as_array().expect("mine array").len(),
            2
        );
        let summaries = evaluations["summaries"]
            .as_array()
            .expect("summaries array");
        assert_eq!(summaries.len(), 2);
        assert!(summaries.iter().all(|item| {
            item.get("subject_id").and_then(Value::as_str) == Some(teacher.id.as_str())
                && !item
                    .get("can_read_comments")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
        }));

        let teacher_comments = documented_rpc(
            &teacher.client,
            "course_evaluation_comments",
            comment_read.clone(),
            200,
            None,
        )
        .await?;
        let teacher_comment_texts: Vec<&str> = teacher_comments["items"]
            .as_array()
            .expect("items array")
            .iter()
            .filter_map(|item| item.get("comment").and_then(Value::as_str))
            .collect();
        assert_eq!(teacher_comment_texts, vec![instructor_comment]);

        documented_rpc(
            &learner.client,
            "course_evaluation_comments",
            comment_read,
            403,
            Some("42501"),
        )
        .await?;

        let account_feedback = "Fictional feedback for one enrolled participant";
        write_evaluation(
            &teacher,
            &run,
            "lecturer",
            "participant",
            &learner.id,
            4,
            account_feedback,
        )
        .await?;
        let individual = json!({
            "p_run_id": run,
            "p_rater_role": "lecturer",
            "p_subject_kind": "participant",
            "p_subject_id": learner.id,
        });
        for recipient in [&client, &learner] {
            let result = documented_rpc(
                &recipient.client,
                "course_evaluation_comments",
                individual.clone(),
                200,
                None,
            )
            .await?;
            let pairs: Vec<(i64, &str)> = result["items"]
                .as_array()
                .expect("items array")
                .iter()
                .map(|item| {
                    (
                        item["score"].as_i64().expect("score"),
                        item["comment"].as_str().expect("comment"),
                    )
                })
                .collect();
            assert_eq!(pairs, vec![(4, account_feedback)]);
        }
        documented_rpc(
            &peer.client,
            "course_evaluation_comments",
            individual,
            403,
            Some("42501"),
        )
        .await?;

        assert_eq!(
            documented_rpc(
                &admin.client,
                "course_evaluations",
                evaluation_read.clone(),
                200,
                None,
            )
            .await?["summaries"]
                .as_array()
                .expect("admin summaries")
                .len(),
            5
        );

        let external_profile = documented_rpc(
            &client.client,
            "company_lecturer_feedback",
            json!({ "p_user_id": teacher.id }),
            200,
            None,
        )
        .await?;
        let reviews = external_profile["reviews"]
            .as_array()
            .expect("reviews array");
        let mut scores: Vec<i64> = reviews
            .iter()
            .map(|item| item["score"].as_i64().expect("review score"))
            .collect();
        scores.sort();
        assert_eq!(scores, vec![4, 5]);
        assert!(reviews.iter().all(|item| {
            let obj = item.as_object().expect("review object");
            !obj.contains_key("comment") && !obj.contains_key("run_id")
        }));
        documented_rpc(
            &learner.client,
            "company_lecturer_feedback",
            json!({ "p_user_id": teacher.id }),
            403,
            Some("42501"),
        )
        .await?;

        action(
            &teacher,
            &run,
            "completion_revoke",
            json!({
                "id": completion,
                "reason": "Fictional verification correction",
            }),
            0,
        )
        .await?;
        assert_eq!(
            download(&learner, &origin, "completion", &completion, json!({}))
                .await?
                .0,
            403
        );

        fixture
            .sql(&format!(
                "insert into public.organisations(id, name)
            values ({other_org_q}, 'Fictional second workspace academy');
            insert into public.course_runs(id, template_id, organisation_id, time_zone)
            values ({other_run_q}, {tmpl_q}, {other_org_q}, 'Europe/Berlin');
            insert into public.jobs(id, course_run_id, title, customer_name, delivery_type, status, amount, currency, rate_unit, total_amount, terms)
            values ({other_job_q}, {other_run_q}, 'Fictional separate workspace job', 'Fictional second workspace academy', 'online', 'filled', 100, 'EUR', 'fixed_total', 100, 'Fictional accepted terms');",
                other_org_q = q(&other_org),
                other_run_q = q(&other_run),
                tmpl_q = q(&template),
                other_job_q = q(&other_job),
            ))
            .await?;

        set_premium(&admin, &other_org, true, 0).await?;
        accept_company_link(&admin, &learner, &lv_id, &other_org).await?;
        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": other_run,
                        "p_user_id": learner.id,
                        "p_status": "enrolled",
                    }),
                )
                .await?,
            "manage_course_enrolment other_run",
        )?;

        let room = open_room(&admin, "Fictional participant transport", &job).await?;
        *room_slot.lock().expect("room mutex") = Some(room.clone());
        let other_room =
            open_room(&admin, "Fictional second participant transport", &other_job).await?;
        *other_room_slot.lock().expect("other_room mutex") = Some(other_room.clone());
        assert!(!room.is_empty() && !other_room.is_empty());

        for (id, expected_room) in [(&run, &room), (&other_run, &other_room)] {
            let rooms = checked(
                learner
                    .client
                    .rpc("course_chat_rooms", json!({ "p_run_id": id }))
                    .await?,
                "course_chat_rooms",
            )?;
            assert!(
                rooms
                    .as_array()
                    .expect("rooms array")
                    .iter()
                    .any(|entry| entry.get("id").and_then(Value::as_str) == Some(expected_room))
            );
        }

        let teacher_events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let learner_events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let peer_events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let other_events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));

        let sub_teacher = subscribe_to_room(
            &teacher.client,
            &room,
            "course_chat_activity",
            &["INSERT", "UPDATE"],
            Arc::clone(&teacher_events),
        )
        .await?;
        let sub_learner = subscribe_to_room(
            &learner.client,
            &room,
            "course_chat_activity",
            &["INSERT", "UPDATE"],
            Arc::clone(&learner_events),
        )
        .await?;
        let sub_peer = subscribe_to_room(
            &peer.client,
            &room,
            "course_chat_activity",
            &["INSERT", "UPDATE"],
            Arc::clone(&peer_events),
        )
        .await?;
        let sub_other = subscribe_to_room(
            &learner.client,
            &other_room,
            "course_chat_activity",
            &["INSERT", "UPDATE"],
            Arc::clone(&other_events),
        )
        .await?;

        let attachment_client_id = random_uuid();
        let (att_status, attachment_receipt) = upload_file(
            &teacher,
            &origin,
            "/functions/v1/files",
            &[
                ("scope", "room"),
                ("kind", "chat"),
                ("room_id", &room),
                ("message_only", "true"),
                ("course_chat", "true"),
                ("client_id", &attachment_client_id),
            ],
            "Course-chat-note.txt",
            "text/plain",
            bytes,
        )
        .await?;
        assert_eq!(att_status, 200, "{attachment_receipt}");
        portal_json_response("/functions/v1/files", att_status, &attachment_receipt)?;
        let attachment = &attachment_receipt["document"];
        assert_eq!(attachment["room_id"], room);
        assert_eq!(
            teacher_events.lock().expect("teacher_events mutex").len(),
            0,
            "An unpublished draft emits no course activity"
        );

        let message = checked(
            teacher
                .client
                .rpc(
                    "send_course_chat_attachment",
                    json!({
                        "p_room_id": room,
                        "p_body": "Fictional course note",
                        "p_client_id": random_uuid(),
                        "p_document_id": attachment["id"],
                        "p_version_id": attachment["current_version_id"],
                    }),
                )
                .await?,
            "send_course_chat_attachment",
        )?
        .as_str()
        .expect("message id")
        .to_owned();

        eventually(
            || {
                teacher_events.lock().expect("t mutex").len() == 1
                    && learner_events.lock().expect("l mutex").len() == 1
            },
            "Teacher and enrolled learner receive the committed opaque update",
            None,
        )
        .await?;

        let first_activity = teacher_events.lock().expect("t mutex")[0].clone();
        assert_eq!(learner_events.lock().expect("l mutex")[0], first_activity);
        let mut activity_keys: Vec<&str> = first_activity
            .as_object()
            .expect("activity object")
            .keys()
            .map(String::as_str)
            .collect();
        activity_keys.sort();
        assert_eq!(activity_keys, vec!["id", "revision", "room_id"]);
        assert_eq!(first_activity["room_id"], room);
        assert_eq!(peer_events.lock().expect("p mutex").len(), 0);

        let chat_version = json!({ "version_id": attachment["current_version_id"] });
        let (pub_status, _, pub_bytes) = download(
            &learner,
            &origin,
            "course_chat_attachment",
            &message,
            chat_version.clone(),
        )
        .await?;
        assert_eq!(pub_status, 200);
        assert_eq!(pub_bytes.as_slice(), bytes);
        assert_eq!(
            download(
                &peer,
                &origin,
                "course_chat_attachment",
                &message,
                chat_version.clone(),
            )
            .await?
            .0,
            403
        );
        assert_eq!(
            download(
                &learner,
                &origin,
                "course_chat_attachment",
                &message,
                json!({ "version_id": random_uuid() }),
            )
            .await?
            .0,
            403
        );

        checked(
            send_chat(&learner, &other_room, "Fictional first company B message").await?,
            "send first company B message",
        )?;
        eventually(
            || other_events.lock().expect("o mutex").len() == 1,
            "The learner receives a live company B marker before deactivation",
            None,
        )
        .await?;

        set_premium(&admin, &org, false, 1).await?;
        documented_rpc(
            &learner.client,
            "course_evaluations",
            evaluation_read,
            403,
            Some("42501"),
        )
        .await?;
        assert_eq!(chat_history(&learner, &room).await?.error_code(), Some("42501"));
        assert_eq!(
            send_chat(&teacher, &room, "Fictional denied message")
                .await?
                .error_code(),
            Some("42501")
        );

        let (std_status, _, std_bytes) =
            download(&learner, &origin, "resource", &resource, json!({})).await?;
        assert_eq!(std_status, 200);
        assert_eq!(std_bytes.as_slice(), bytes);
        assert_eq!(
            download(
                &learner,
                &origin,
                "course_chat_attachment",
                &message,
                chat_version.clone(),
            )
            .await?
            .0,
            403
        );

        let inspection = json!({
            "p_organisation_id": org,
            "p_run_id": run,
            "p_reason": "Review the retained fictional mark after deactivation",
        });
        let retained_attendance = documented_rpc(
            &admin.client,
            "inspect_retained_course_attendance",
            inspection.clone(),
            200,
            None,
        )
        .await?;
        assert_eq!(retained_attendance["time_zone"], "Europe/Berlin");
        assert!(retained_attendance["next_cursor"].is_null());
        let att_items = retained_attendance["items"]
            .as_array()
            .expect("retained attendance items");
        assert_eq!(att_items.len(), 1);
        assert_eq!(att_items[0]["session_id"], session);
        assert_eq!(att_items[0]["user_id"], learner.id);
        assert_eq!(att_items[0]["status"], "present");

        documented_rpc(
            &teacher.client,
            "inspect_retained_course_attendance",
            inspection.clone(),
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(
            &admin.client,
            "inspect_retained_course_attendance",
            json!({
                "p_organisation_id": org,
                "p_run_id": other_run,
                "p_reason": "Review the retained fictional mark after deactivation",
            }),
            403,
            Some("42501"),
        )
        .await?;

        let file_reason = "Review the fictional retained file after deactivation";
        let file_inspection = json!({
            "p_organisation_id": org,
            "p_run_id": run,
            "p_reason": file_reason,
        });
        let retained_files = documented_rpc(
            &admin.client,
            "inspect_retained_course_files",
            file_inspection.clone(),
            200,
            None,
        )
        .await?;
        let retained_material = retained_files["items"]
            .as_array()
            .expect("retained files items")
            .iter()
            .find(|file| file.get("id").and_then(Value::as_str) == Some(resource.as_str()))
            .expect("retained material item");
        assert_eq!(retained_material["file_kind"], "material");
        assert_eq!(
            retained_material["version_id"],
            document["current_version_id"]
        );
        assert!(
            !retained_material
                .as_object()
                .expect("retained_material object")
                .contains_key("object_path")
        );

        let file_options = json!({
            "organisation_id": org,
            "run_id": run,
            "file_kind": retained_material["file_kind"],
            "version_id": retained_material["version_id"],
            "reason": file_reason,
        });
        assert_eq!(
            download(
                &teacher,
                &origin,
                "retained_course_file",
                &resource,
                file_options.clone(),
            )
            .await?
            .0,
            403
        );
        assert_eq!(
            download(
                &admin,
                &origin,
                "retained_course_file",
                &resource,
                json!({
                    "organisation_id": org,
                    "run_id": other_run,
                    "file_kind": retained_material["file_kind"],
                    "version_id": retained_material["version_id"],
                    "reason": file_reason,
                }),
            )
            .await?
            .0,
            403
        );
        assert_eq!(
            download(
                &admin,
                &origin,
                "retained_course_file",
                &resource,
                json!({
                    "organisation_id": org,
                    "run_id": run,
                    "file_kind": retained_material["file_kind"],
                    "version_id": random_uuid(),
                    "reason": file_reason,
                }),
            )
            .await?
            .0,
            403
        );
        let (arch_status, arch_headers, arch_bytes) = download(
            &admin,
            &origin,
            "retained_course_file",
            &resource,
            file_options.clone(),
        )
        .await?;
        assert_eq!(arch_status, 200);
        assert_eq!(
            header_str(&arch_headers, "cache-control"),
            "no-store, private"
        );
        assert_eq!(arch_bytes.as_slice(), bytes);
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from public.audit_events
            where action = 'course.retained_file_download_authorized' and resource_id = {}
              and actor_id = {} and details->>'file_id' = {}",
                    q(&run),
                    q(&admin.id),
                    q(&resource),
                ))
                .await?,
            "1"
        );

        let blocked_revision = fixture
            .sql(&format!(
                "update public.course_chat_activity
            set revision = gen_random_uuid() where room_id = {} returning revision",
                q(&room)
            ))
            .await?;
        assert!(
            blocked_revision.len() == 36
                && blocked_revision
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() || b == b'-'),
            "expected UUID revision, got {blocked_revision}"
        );
        let other_message = checked(
            send_chat(
                &learner,
                &other_room,
                "Fictional message while company A is disabled",
            )
            .await?,
            "send message while company A is disabled",
        )?;
        eventually(
            || other_events.lock().expect("o mutex").len() == 2,
            "The same learner socket still receives company B activity",
            None,
        )
        .await?;
        assert!(
            other_events
                .lock()
                .expect("o mutex")
                .iter()
                .all(|event| event.get("room_id").and_then(Value::as_str) == Some(&other_room))
        );
        let other_history = checked(
            chat_history(&learner, &other_room).await?,
            "chat history otherRoom",
        )?;
        assert!(
            other_history
                .as_array()
                .expect("other_history array")
                .iter()
                .any(|entry| entry.get("id") == Some(&other_message))
        );
        assert_eq!(
            *learner_events.lock().expect("l mutex"),
            vec![first_activity.clone()]
        );
        assert_eq!(
            *teacher_events.lock().expect("t mutex"),
            vec![first_activity.clone()]
        );

        set_premium(&admin, &org, true, 2).await?;
        documented_rpc(
            &admin.client,
            "inspect_retained_course_attendance",
            inspection,
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(
            &admin.client,
            "inspect_retained_course_files",
            file_inspection,
            403,
            Some("42501"),
        )
        .await?;
        assert_eq!(
            download(
                &admin,
                &origin,
                "retained_course_file",
                &resource,
                file_options,
            )
            .await?
            .0,
            403
        );
        let restored_history = checked(chat_history(&learner, &room).await?, "restored history")?;
        assert!(
            restored_history
                .as_array()
                .expect("restored_history array")
                .iter()
                .any(|entry| entry.get("id").and_then(Value::as_str) == Some(&message))
        );
        let (restored_status, _, restored_bytes) = download(
            &learner,
            &origin,
            "course_chat_attachment",
            &message,
            chat_version.clone(),
        )
        .await?;
        assert_eq!(restored_status, 200);
        assert_eq!(restored_bytes.as_slice(), bytes);

        checked(
            send_chat(&teacher, &room, "Fictional message after Premium restoration").await?,
            "send message after Premium restoration",
        )?;
        eventually(
            || {
                teacher_events.lock().expect("t mutex").len() >= 2
                    && learner_events.lock().expect("l mutex").len() >= 2
            },
            "The existing company A subscriptions resume after reactivation",
            None,
        )
        .await?;
        let (l_snapshot, t_snapshot) = {
            let l = learner_events.lock().expect("l mutex").clone();
            let t = teacher_events.lock().expect("t mutex").clone();
            (l, t)
        };
        assert_eq!(l_snapshot.len(), 2);
        assert_eq!(t_snapshot, l_snapshot);
        let restored_activity = l_snapshot[1].clone();
        assert_eq!(restored_activity["room_id"], room);
        assert_ne!(
            restored_activity["revision"].as_str(),
            Some(blocked_revision.as_str())
        );
        assert_ne!(restored_activity["revision"], first_activity["revision"]);

        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": run,
                        "p_user_id": learner.id,
                        "p_status": "removed",
                    }),
                )
                .await?,
            "manage_course_enrolment removed",
        )?;
        assert_eq!(
            download(&learner, &origin, "resource", &resource, json!({}))
                .await?
                .0,
            403
        );
        assert_eq!(
            download(
                &learner,
                &origin,
                "course_chat_attachment",
                &message,
                chat_version,
            )
            .await?
            .0,
            403
        );
        assert_eq!(chat_history(&learner, &room).await?.error_code(), Some("42501"));

        checked(
            send_chat(&teacher, &room, "Fictional note sent after withdrawal").await?,
            "send note after withdrawal",
        )?;
        eventually(
            || teacher_events.lock().expect("t mutex").len() == 3,
            "Teacher's existing Realtime channel receives the next revision",
            None,
        )
        .await?;
        sleep(Duration::from_millis(1200)).await;
        assert_eq!(
            *learner_events.lock().expect("l mutex"),
            vec![first_activity, restored_activity],
            "The previously connected learner receives neither the disabled revision nor activity after withdrawal"
        );
        assert_eq!(*peer_events.lock().expect("p mutex"), Vec::<Value>::new());

        let blocks_res = checked(
            client
                .client
                .rpc_get("company_lecturer_blocks", &[("p_organisation_id", &org)])
                .await?,
            "company_lecturer_blocks",
        )?;
        let block_row = blocks_res["rows"]
            .as_array()
            .expect("blocks rows")
            .iter()
            .find(|row| row.get("lecturer_id").and_then(Value::as_str) == Some(teacher.id.as_str()));
        assert_eq!(
            block_row.and_then(|r| r.get("blocked")).and_then(Value::as_bool),
            Some(false)
        );

        let block = json!({
            "p_organisation_id": org,
            "p_lecturer_id": teacher.id,
            "p_blocked": true,
            "p_expected_version": 0,
        });
        documented_rpc(
            &client.client,
            "set_company_lecturer_block",
            block,
            200,
            None,
        )
        .await?;
        assert_eq!(
            teacher
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?
                .status,
            403
        );
        assert_eq!(
            teacher
                .client
                .rpc("course_chat_messages", json!({ "p_room_id": room }))
                .await?
                .status,
            403
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select status from public.job_claims where id={}",
                    q(&claim)
                ))
                .await?
                .trim(),
            "confirmed"
        );
        documented_rpc(
            &admin.client,
            "set_company_lecturer_block",
            json!({
                "p_organisation_id": org,
                "p_lecturer_id": teacher.id,
                "p_blocked": false,
                "p_expected_version": 1,
            }),
            200,
            None,
        )
        .await?;
        assert_eq!(workspace(&teacher, &run).await?["id"], run);

        sub_teacher.unsubscribe().await;
        sub_learner.unsubscribe().await;
        sub_peer.unsubscribe().await;
        sub_other.unsubscribe().await;

        println!(
            "PASS: actual Auth/REST/Edge/file format validation/Storage/Realtime: reviewed materials, private submissions, protected PDFs, scoped course evaluations, lecturer restrictions, private chat attachments, two-company Premium revocation and restoration, and enrolment withdrawal."
        );
        Ok(())
    })
    .await
    .expect("api_course_workspace failed");
}
