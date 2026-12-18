use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::api::{
    ApiFixture, ApiResponse, SupabaseClient, TestActor, checked, multipart_body, test_actor_headers,
};
use crate::qa::contracts::verify_account_http_response;
use crate::qa::util::{QaError, load_env_file, random_uuid, test_workspace_root};

fn env_or_test_local(key: &str) -> Option<String> {
    if let Ok(val) = std::env::var(key)
        && !val.is_empty()
    {
        return Some(val);
    }
    let env_path = test_workspace_root().join(".env.test.local");
    if env_path.is_file()
        && let Ok(map) = load_env_file(&env_path)
    {
        return map.get(key).filter(|v| !v.is_empty()).cloned();
    }
    None
}

async fn create_disposable_actor(
    fixture: &ApiFixture,
    role: &str,
    extra_users: &Arc<Mutex<Vec<String>>>,
    all_actors: &Arc<Mutex<Vec<String>>>,
) -> Result<TestActor, QaError> {
    let email = format!("permanent-delete-{}@example.invalid", random_uuid());
    let password =
        env_or_test_local("E2E_PASSWORD").unwrap_or_else(|| format!("Aa1!{}", random_uuid()));
    let created = checked(
        fixture
            .service
            .admin_create_user(&email, &password, true)
            .await?,
        "Create fictional account",
    )?;
    let user_id = created
        .get("id")
        .or_else(|| created.get("user").and_then(|u| u.get("id")))
        .and_then(Value::as_str)
        .ok_or_else(|| QaError::new("Created user missing id"))?
        .to_owned();
    {
        extra_users
            .lock()
            .expect("extra_users mutex")
            .push(user_id.clone());
        all_actors
            .lock()
            .expect("all_actors mutex")
            .push(user_id.clone());
    }
    checked(
        fixture
            .service
            .from("user_roles")
            .insert(json!({ "user_id": user_id, "role": role }))
            .execute()
            .await?,
        "Assign fictional role",
    )?;
    let client = fixture.anon_client()?;
    checked(
        client.sign_in_with_password(&email, &password).await?,
        "Native sign-in",
    )?;
    Ok(TestActor {
        id: user_id,
        email,
        client,
    })
}

async fn deletion_request(
    actor: &TestActor,
    origin: &str,
    path: &str,
    body: Option<Value>,
    method: Option<Method>,
) -> Result<(u16, Value), QaError> {
    let actual_method = method.unwrap_or_else(|| {
        if body.is_some() {
            Method::POST
        } else {
            Method::GET
        }
    });
    let rel = format!("/functions/v1/accounts/v1/deletions/{path}");
    let mut headers = HeaderMap::new();
    if body.is_some() {
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    }
    let resp = actor
        .client
        .request_json(
            actual_method.clone(),
            &rel,
            Some(origin),
            Some(&headers),
            body,
        )
        .await?;
    let status = resp.status;
    let payload = if let Some(data) = resp.data {
        data
    } else if let Some(err) = resp.error {
        json!({
            "code": err.code,
            "error": err.code,
            "message": err.message,
        })
    } else {
        Value::Null
    };
    verify_account_http_response(
        &format!("deletions/{path}"),
        actual_method.as_str(),
        status,
        &payload,
    )?;
    Ok((status, payload))
}

async fn confirm_deletion(
    actor: &TestActor,
    origin: &str,
    kind: &str,
    id: &str,
) -> Result<(u16, Value), QaError> {
    let preview = deletion_request(
        actor,
        origin,
        "preview",
        Some(json!({ "kind": kind, "id": id })),
        None,
    )
    .await?;
    assert_eq!(preview.0, 200, "{}", preview.1);
    assert_eq!(preview.1["can_confirm"], true, "{}", preview.1["blockers"]);
    deletion_request(
        actor,
        origin,
        "confirm",
        Some(json!({
            "plan_id": preview.1["plan_id"],
            "request_id": random_uuid(),
            "confirmation": "DELETE",
        })),
        Some(Method::DELETE),
    )
    .await
}

async fn storage_info(
    client: &SupabaseClient,
    bucket: &str,
    object_path: &str,
) -> Result<ApiResponse<Value>, QaError> {
    client
        .request_json(
            Method::GET,
            &format!("/storage/v1/object/info/{bucket}/{object_path}"),
            None,
            None,
            None,
        )
        .await
}

async fn admin_get_user_error_code(
    service: &SupabaseClient,
    user_id: &str,
) -> Result<Option<String>, QaError> {
    let mut headers = HeaderMap::new();
    headers.insert(
        HeaderName::from_static("x-supabase-api-version"),
        HeaderValue::from_static("2024-01-01"),
    );
    let (status, _, bytes) = service
        .request_raw(
            Method::GET,
            &format!("/auth/v1/admin/users/{user_id}"),
            headers,
            None,
        )
        .await?;
    if (200..300).contains(&status) {
        return Ok(None);
    }
    let val: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Ok(val
        .get("error_code")
        .or_else(|| val.get("code"))
        .and_then(Value::as_str)
        .map(str::to_owned))
}

/// Ported from `scripts/permanent-deletion-api-check.mjs`.
/// Verifies permanent deletion previews, Storage writer barriers, fence behavior,
/// native account hard deletion, stale-token denial, and company-only job deletion.
#[tokio::test]
async fn api_permanent_deletion() {
    if !qa::require_portal_test_mode("api_permanent_deletion") {
        return;
    }

    qa::api::with_api_fixture(|fixture| async move {
        let origin = env_or_test_local("PORTAL_APP_ORIGIN")
            .unwrap_or_else(|| fixture.recovery_endpoints.app_origin.clone());

        let extra_users: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let all_actors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let documents: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let objects: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let leases: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let organisations: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let templates: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let runs: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let jobs: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

        let cleanup_service = fixture.service.clone();
        let c_extra_users = Arc::clone(&extra_users);
        let c_all_actors = Arc::clone(&all_actors);
        let c_documents = Arc::clone(&documents);
        let c_objects = Arc::clone(&objects);
        let c_leases = Arc::clone(&leases);
        let c_organisations = Arc::clone(&organisations);
        let c_templates = Arc::clone(&templates);
        let c_runs = Arc::clone(&runs);
        let c_jobs = Arc::clone(&jobs);
        fixture.defer(async move {
            let extra_snapshot = { c_extra_users.lock().expect("extra_users mutex").clone() };
            let actors_snapshot = { c_all_actors.lock().expect("all_actors mutex").clone() };
            let docs_snapshot = { c_documents.lock().expect("documents mutex").clone() };
            let objs_snapshot = { c_objects.lock().expect("objects mutex").clone() };
            let leases_snapshot = { c_leases.lock().expect("leases mutex").clone() };
            let orgs_snapshot = { c_organisations.lock().expect("organisations mutex").clone() };
            let tmpl_snapshot = { c_templates.lock().expect("templates mutex").clone() };
            let runs_snapshot = { c_runs.lock().expect("runs mutex").clone() };
            let jobs_snapshot = { c_jobs.lock().expect("jobs mutex").clone() };

            for lease in leases_snapshot {
                checked(
                    cleanup_service
                        .rpc("deletion_upload_end", json!({ "p_lease_id": lease }))
                        .await?,
                    "Release owned failed-fixture writer",
                )?;
            }
            if !objs_snapshot.is_empty() {
                let unique: HashSet<String> = objs_snapshot.into_iter().collect();
                let unique_vec: Vec<String> = unique.into_iter().collect();
                let obj_refs: Vec<&str> = unique_vec.iter().map(String::as_str).collect();
                for bucket in ["portal-clean", "portal-quarantine"] {
                    checked(
                        cleanup_service.storage_remove(bucket, &obj_refs).await?,
                        "Remove owned fixture objects",
                    )?;
                }
            }
            if !docs_snapshot.is_empty() {
                let doc_refs: Vec<&str> = docs_snapshot.iter().map(String::as_str).collect();
                checked(
                    cleanup_service
                        .from("documents")
                        .update(json!({ "current_version_id": Value::Null }))
                        .in_list("id", &doc_refs)
                        .execute()
                        .await?,
                    "Detach owned version pointers",
                )?;
                checked(
                    cleanup_service
                        .from("document_versions")
                        .delete()
                        .in_list("document_id", &doc_refs)
                        .execute()
                        .await?,
                    "Remove owned fixture versions",
                )?;
                checked(
                    cleanup_service
                        .from("documents")
                        .delete()
                        .in_list("id", &doc_refs)
                        .execute()
                        .await?,
                    "Remove owned fixture documents",
                )?;
            }
            if !actors_snapshot.is_empty() {
                let actor_refs: Vec<&str> = actors_snapshot.iter().map(String::as_str).collect();
                if !jobs_snapshot.is_empty() {
                    let job_refs: Vec<&str> = jobs_snapshot.iter().map(String::as_str).collect();
                    checked(
                        cleanup_service
                            .from("jobs")
                            .delete()
                            .in_list("id", &job_refs)
                            .execute()
                            .await?,
                        "Remove exact owned job fixtures",
                    )?;
                }
                if !runs_snapshot.is_empty() {
                    let run_refs: Vec<&str> = runs_snapshot.iter().map(String::as_str).collect();
                    checked(
                        cleanup_service
                            .from("course_runs")
                            .delete()
                            .in_list("id", &run_refs)
                            .execute()
                            .await?,
                        "Remove exact owned run fixtures",
                    )?;
                }
                if !tmpl_snapshot.is_empty() {
                    let tmpl_refs: Vec<&str> = tmpl_snapshot.iter().map(String::as_str).collect();
                    checked(
                        cleanup_service
                            .from("course_templates")
                            .delete()
                            .in_list("id", &tmpl_refs)
                            .execute()
                            .await?,
                        "Remove exact owned template fixtures",
                    )?;
                }
                checked(
                    cleanup_service
                        .from("client_organisation_memberships")
                        .delete()
                        .in_list("user_id", &actor_refs)
                        .execute()
                        .await?,
                    "Remove owned membership fixtures",
                )?;
                if !orgs_snapshot.is_empty() {
                    let org_refs: Vec<&str> = orgs_snapshot.iter().map(String::as_str).collect();
                    checked(
                        cleanup_service
                            .from("organisations")
                            .delete()
                            .in_list("id", &org_refs)
                            .execute()
                            .await?,
                        "Remove exact owned organisation fixtures",
                    )?;
                }
                checked(
                    cleanup_service
                        .from("audit_events")
                        .delete()
                        .in_list("resource_id", &actor_refs)
                        .execute()
                        .await?,
                    "Remove reduced owned activity fixtures",
                )?;
            }
            if !extra_snapshot.is_empty() {
                let extra_refs: Vec<&str> = extra_snapshot.iter().map(String::as_str).collect();
                checked(
                    cleanup_service
                        .from("audit_events")
                        .delete()
                        .in_list("actor_id", &extra_refs)
                        .execute()
                        .await?,
                    "Remove owned audit fixtures",
                )?;
                for id in extra_snapshot {
                    checked(
                        cleanup_service.admin_delete_user(&id).await?,
                        "Remove owned fixture identity",
                    )?;
                }
            }
            Ok(())
        });

        let admin = fixture.actor("del-admin", "admin").await?;
        let teacher = fixture.actor("del-teacher", "lecturer").await?;
        let peer = fixture.actor("del-peer", "lecturer").await?;
        let unused = create_disposable_actor(&fixture, "lecturer", &extra_users, &all_actors).await?;
        {
            let mut guard = all_actors.lock().expect("all_actors mutex");
            guard.push(admin.id.clone());
            guard.push(teacher.id.clone());
            guard.push(peer.id.clone());
        }

        assert_eq!(
            deletion_request(
                &admin,
                &origin,
                "preview",
                Some(json!({ "kind": "account", "id": unused.id })),
                None,
            )
            .await?
            .0,
            200,
            "An active password-only administrator can preview a subordinate account deletion"
        );

        fixture.password_only(&admin.client).await?;
        fixture.password_only(&peer.client).await?;
        fixture.password_only(&teacher.client).await?;

        checked(
            unused
                .client
                .rpc(
                    "save_profile_details",
                    json!({
                        "p_payload": {
                            "country": "Fictional",
                            "labels": ["Deletion fixture"],
                            "languages": [],
                            "teaching_experience": "Fictional fixture only",
                        }
                    }),
                )
                .await?,
            "Exercise profile activity before account deletion",
        )?;

        assert_eq!(
            deletion_request(
                &peer,
                &origin,
                "preview",
                Some(json!({ "kind": "account", "id": unused.id })),
                None,
            )
            .await?
            .0,
            403,
            "Ordinary account cannot delete another account"
        );
        assert_eq!(
            deletion_request(
                &admin,
                &origin,
                "preview",
                Some(json!({ "kind": "account", "id": admin.id })),
                None,
            )
            .await?
            .0,
            403,
            "Self deletion remains protected"
        );

        // Exercise the actual files Edge lease and file format validation path for version one, then
        // stage a second delayed writer to inspect the barrier without timing sleeps.
        let boundary = format!("----luminovia-del-{}", random_uuid());
        let upload_body = multipart_body(
            &boundary,
            &[
                ("scope", "personal"),
                ("kind", "material"),
                ("client_id", &random_uuid()),
            ],
            &[(
                "file",
                "Fictional deletion.txt",
                "text/plain",
                b"Fictional scanned deletion material.",
            )],
        );
        let mut upload_headers = test_actor_headers(&teacher, &origin)?;
        upload_headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
                .map_err(|e| QaError::new(format!("Invalid multipart Content-Type: {e}")))?,
        );
        let (uploaded_status, _, uploaded_bytes) = teacher
            .client
            .request_raw(
                Method::POST,
                "/functions/v1/files",
                upload_headers,
                Some(upload_body),
            )
            .await?;
        let uploaded_body: Value = serde_json::from_slice(&uploaded_bytes)?;
        assert_eq!(uploaded_status, 200, "{uploaded_body}");
        assert_eq!(uploaded_body["document"]["status"], "clean");

        let first_doc_id = uploaded_body["document"]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing uploaded document id"))?
            .to_owned();
        let current_ver_id = uploaded_body["document"]["current_version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing uploaded current_version_id"))?;
        let first_version = checked(
            fixture
                .service
                .from("document_versions")
                .select("id,object_path")
                .eq("id", current_ver_id)
                .single()
                .execute()
                .await?,
            "Find exact scanned version",
        )?;
        let first_version_id = first_version["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing first version id"))?
            .to_owned();
        let first_object_path = first_version["object_path"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing first object_path"))?
            .to_owned();
        {
            documents
                .lock()
                .expect("documents mutex")
                .push(first_doc_id.clone());
            objects
                .lock()
                .expect("objects mutex")
                .push(first_object_path.clone());
        }

        let reservation = checked(
            teacher
                .client
                .rpc(
                    "reserve_document",
                    json!({
                        "p_name": "Fictional later deletion.txt",
                        "p_mime": "text/plain",
                        "p_size": 25,
                        "p_scope": "personal",
                        "p_kind": "material",
                        "p_room_id": null,
                        "p_job_id": null,
                        "p_client_id": random_uuid(),
                        "p_replace_id": first_doc_id,
                        "p_owner_id": null,
                    }),
                )
                .await?,
            "Reserve actual second version",
        )?;
        let res_doc_id = reservation["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing reservation.document_id"))?
            .to_owned();
        let res_ver_id = reservation["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing reservation.version_id"))?
            .to_owned();
        let path = reservation["object_path"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing reservation.object_path"))?
            .to_owned();
        assert_ne!(res_ver_id, first_version_id);
        {
            objects.lock().expect("objects mutex").push(path.clone());
        }

        let lease_val = checked(
            fixture
                .service
                .rpc(
                    "deletion_upload_begin",
                    json!({
                        "p_document_id": res_doc_id,
                        "p_version_id": res_ver_id,
                    }),
                )
                .await?,
            "Start native writer lease",
        )?;
        let lease = lease_val
            .as_str()
            .ok_or_else(|| QaError::new("Expected lease string"))?
            .to_owned();
        {
            leases.lock().expect("leases mutex").push(lease.clone());
        }

        checked(
            fixture
                .service
                .storage_upload(
                    "portal-quarantine",
                    &path,
                    "text/plain",
                    b"Fictional deletion bytes.".to_vec(),
                )
                .await?,
            "Write native quarantine object",
        )?;

        assert_eq!(
            deletion_request(
                &peer,
                &origin,
                "preview",
                Some(json!({ "kind": "document", "id": res_doc_id })),
                None,
            )
            .await?
            .0,
            403,
            "Unrelated peer cannot purge private document"
        );
        assert_eq!(
            deletion_request(
                &admin,
                &origin,
                "preview",
                Some(json!({ "kind": "document", "id": res_doc_id })),
                None,
            )
            .await?
            .0,
            403,
            "Administrator cannot purge another actor's private document"
        );

        let pending = confirm_deletion(&teacher, &origin, "document", &res_doc_id).await?;
        assert_eq!(pending.0, 202, "{}", pending.1);
        assert_eq!(pending.1["status"], "pending");
        let operation_id = pending.1["operation_id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing operation_id"))?
            .to_owned();

        assert!(
            storage_info(&fixture.service, "portal-quarantine", &path)
                .await?
                .error
                .is_none(),
            "Active writer barrier prevents premature object removal"
        );
        assert!(
            fixture
                .service
                .rpc(
                    "deletion_upload_begin",
                    json!({
                        "p_document_id": res_doc_id,
                        "p_version_id": res_ver_id,
                    }),
                )
                .await?
                .error
                .is_some(),
            "Deletion fence rejects new writers"
        );

        // An already-running writer cannot resurrect bytes after this lease drains.
        let promotion = fixture
            .service
            .storage_upload(
                "portal-clean",
                &path,
                "text/plain",
                b"Fictional deletion bytes.".to_vec(),
            )
            .await?;
        if promotion.error.is_none() {
            objects.lock().expect("objects mutex").push(path.clone());
        }

        checked(
            fixture
                .service
                .rpc("deletion_upload_end", json!({ "p_lease_id": lease }))
                .await?,
            "Release settled native writer",
        )?;
        {
            let mut guard = leases.lock().expect("leases mutex");
            if let Some(pos) = guard.iter().position(|l| l == &lease) {
                guard.remove(pos);
            }
        }

        let deleted = deletion_request(
            &teacher,
            &origin,
            &format!("operations/{operation_id}"),
            Some(json!({})),
            None,
        )
        .await?;
        assert_eq!(deleted.0, 200, "{}", deleted.1);
        assert_eq!(deleted.1["status"], "completed");

        let mut old_download_headers = test_actor_headers(&teacher, &origin)?;
        old_download_headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let old_download_body = serde_json::to_vec(&json!({
            "action": "download",
            "id": first_doc_id,
            "version_id": first_version_id,
        }))?;
        let (old_download_status, _, _) = teacher
            .client
            .request_raw(
                Method::POST,
                "/functions/v1/files",
                old_download_headers,
                Some(old_download_body),
            )
            .await?;
        assert!(
            matches!(old_download_status, 403 | 404),
            "Old exact gateway download cannot return deleted bytes, got {old_download_status}"
        );

        for bucket in ["portal-clean", "portal-quarantine"] {
            for exact_path in [&first_object_path, &path] {
                let info = storage_info(&fixture.service, bucket, exact_path).await?;
                assert_eq!(
                    info.error_code(),
                    Some("NoSuchKey"),
                    "Exact object is actually absent"
                );
                let upload_resp = fixture
                    .service
                    .storage_upload(
                        bucket,
                        exact_path,
                        "application/octet-stream",
                        b"Must never reappear".to_vec(),
                    )
                    .await?;
                assert!(
                    upload_resp.error.is_some(),
                    "Old exact path is fenced after completion"
                );
            }
        }

        assert_eq!(
            checked(
                fixture
                    .service
                    .from("documents")
                    .select("id")
                    .eq("id", &res_doc_id)
                    .execute()
                    .await?,
                "Check physical document removal",
            )?,
            json!([])
        );
        assert_eq!(
            checked(
                fixture
                    .service
                    .from("document_versions")
                    .select("id")
                    .eq("document_id", &res_doc_id)
                    .execute()
                    .await?,
                "Check all-version removal",
            )?,
            json!([])
        );
        assert_eq!(
            deletion_request(
                &teacher,
                &origin,
                &format!("operations/{operation_id}"),
                Some(json!({})),
                None,
            )
            .await?
            .1["status"],
            "completed",
            "Retry does not recreate removed resource"
        );
        println!(
            "PASS Native Storage writer barrier, both buckets, physical all-version removal, retry and old-path rejection"
        );

        let removed_account = confirm_deletion(&admin, &origin, "account", &unused.id).await?;
        assert_eq!(removed_account.0, 200, "{}", removed_account.1);
        assert_eq!(removed_account.1["status"], "completed");
        assert_eq!(
            admin_get_user_error_code(&fixture.service, &unused.id)
                .await?
                .as_deref(),
            Some("user_not_found")
        );
        assert_eq!(
            checked(
                fixture
                    .service
                    .from("profiles")
                    .select("id")
                    .eq("id", &unused.id)
                    .execute()
                    .await?,
                "Check profile absence",
            )?,
            json!([])
        );
        let preserved_audit = checked(
            fixture
                .service
                .from("audit_events")
                .select("actor_id")
                .eq("resource_id", &unused.id)
                .eq("action", "profile.details.saved")
                .execute()
                .await?,
            "Check reduced activity attribution",
        )?;
        let audit_rows = preserved_audit
            .as_array()
            .ok_or_else(|| QaError::new("Expected preservedAudit array"))?;
        assert_eq!(audit_rows.len(), 1);
        assert_eq!(audit_rows[0]["actor_id"], Value::Null);

        let stale = unused
            .client
            .request_json(Method::GET, "/functions/v1/accounts/v1/me", None, None, None)
            .await?;
        assert!(
            matches!(stale.status, 401 | 403),
            "Issued token cannot regain application access after native deletion, got {}",
            stale.status
        );
        {
            let mut guard = extra_users.lock().expect("extra_users mutex");
            if let Some(pos) = guard.iter().position(|u| u == &unused.id) {
                guard.remove(pos);
            }
        }
        println!(
            "PASS Native account hard deletion, actual profile/Auth absence, old-token denial and self/peer protections"
        );

        // Native company authority must reach the same worker through the caller's
        // real JWT, never through an administrative role or a submitted owner ID.
        let company = fixture.actor("del-company", "client").await?;
        {
            all_actors
                .lock()
                .expect("all_actors mutex")
                .push(company.id.clone());
        }
        fixture.password_only(&company.client).await?;

        let own_organisation = random_uuid();
        let foreign_organisation = random_uuid();
        let template = random_uuid();
        let own_run = random_uuid();
        let retained_own_run = random_uuid();
        let foreign_run = random_uuid();
        let own_job = random_uuid();
        let retained_own_job = random_uuid();
        let foreign_job = random_uuid();
        {
            organisations
                .lock()
                .expect("organisations mutex")
                .extend([own_organisation.clone(), foreign_organisation.clone()]);
            templates
                .lock()
                .expect("templates mutex")
                .push(template.clone());
            runs.lock()
                .expect("runs mutex")
                .extend([own_run.clone(), retained_own_run.clone(), foreign_run.clone()]);
            jobs.lock()
                .expect("jobs mutex")
                .extend([own_job.clone(), retained_own_job.clone(), foreign_job.clone()]);
        }

        checked(
            fixture
                .service
                .from("organisations")
                .insert(json!([
                    {
                        "id": own_organisation,
                        "name": format!("Fictional deletion company {own_organisation}"),
                    },
                    {
                        "id": foreign_organisation,
                        "name": format!("Fictional other company {foreign_organisation}"),
                    },
                ]))
                .execute()
                .await?,
            "Create owned company fixtures",
        )?;
        checked(
            fixture
                .service
                .from("course_templates")
                .insert(json!({
                    "id": template,
                    "title": "Fictional company deletion template",
                }))
                .execute()
                .await?,
            "Create owned template",
        )?;
        checked(
            fixture
                .service
                .from("course_runs")
                .insert(json!([
                    { "id": own_run, "template_id": template, "organisation_id": own_organisation },
                    { "id": retained_own_run, "template_id": template, "organisation_id": own_organisation },
                    { "id": foreign_run, "template_id": template, "organisation_id": foreign_organisation },
                ]))
                .execute()
                .await?,
            "Create authoritative organisation links",
        )?;
        let job_rows: Vec<Value> = [
            (&own_job, &own_run),
            (&retained_own_job, &retained_own_run),
            (&foreign_job, &foreign_run),
        ]
        .into_iter()
        .map(|(job_id, run_id)| {
            json!({
                "id": job_id,
                "course_run_id": run_id,
                "title": format!("Fictional company deletion {job_id}"),
                "customer_name": "Fictional display label grants no ownership",
                "delivery_type": "online",
                "status": "draft",
                "amount": 0,
                "total_amount": 0,
                "currency": "EUR",
                "rate_unit": "fixed_total",
                "terms": "Fictional test only",
                "created_by": admin.id,
            })
        })
        .collect();
        checked(
            fixture
                .service
                .from("jobs")
                .insert(Value::Array(job_rows))
                .execute()
                .await?,
            "Create owned draft jobs",
        )?;

        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": company.id,
                        "p_organisation_id": own_organisation,
                        "p_remove": false,
                    }),
                )
                .await?,
            "Grant actual company membership",
        )?;

        let company_targets =
            deletion_request(&company, &origin, "resources?kind=job", None, None).await?;
        assert_eq!(company_targets.0, 200);
        let target_ids: HashSet<String> = company_targets.1["items"]
            .as_array()
            .ok_or_else(|| QaError::new("Expected items array"))?
            .iter()
            .filter_map(|entry| entry["id"].as_str().map(str::to_owned))
            .collect();
        assert_eq!(
            target_ids,
            HashSet::from([own_job.clone(), retained_own_job.clone()])
        );

        assert_eq!(
            deletion_request(
                &company,
                &origin,
                "preview",
                Some(json!({ "kind": "job", "id": foreign_job })),
                None,
            )
            .await?
            .0,
            403,
            "Known foreign UUID grants no deletion authority"
        );

        let reviewed_company_plan = deletion_request(
            &company,
            &origin,
            "preview",
            Some(json!({ "kind": "job", "id": retained_own_job })),
            None,
        )
        .await?;
        assert_eq!(reviewed_company_plan.0, 200);
        assert_eq!(reviewed_company_plan.1["can_confirm"], true);

        let company_deleted = confirm_deletion(&company, &origin, "job", &own_job).await?;
        assert_eq!(company_deleted.0, 200, "{}", company_deleted.1);
        assert_eq!(company_deleted.1["status"], "completed");

        assert_eq!(
            checked(
                fixture
                    .service
                    .from("jobs")
                    .select("id")
                    .eq("id", &own_job)
                    .execute()
                    .await?,
                "Verify actual company job removal",
            )?,
            json!([])
        );
        let foreign_jobs = checked(
            fixture
                .service
                .from("jobs")
                .select("id")
                .eq("id", &foreign_job)
                .execute()
                .await?,
            "Verify foreign job retained",
        )?;
        assert_eq!(
            foreign_jobs
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            1
        );

        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": company.id,
                        "p_organisation_id": own_organisation,
                        "p_remove": true,
                    }),
                )
                .await?,
            "Revoke membership against existing company token",
        )?;

        assert_eq!(
            deletion_request(
                &company,
                &origin,
                "confirm",
                Some(json!({
                    "plan_id": reviewed_company_plan.1["plan_id"],
                    "request_id": random_uuid(),
                    "confirmation": "DELETE",
                })),
                None,
            )
            .await?
            .0,
            403,
            "Revocation invalidates an already reviewed plan"
        );
        assert_eq!(
            deletion_request(&company, &origin, "resources?kind=job", None, None)
                .await?
                .1["items"],
            json!([])
        );
        let retained_jobs = checked(
            fixture
                .service
                .from("jobs")
                .select("id")
                .eq("id", &retained_own_job)
                .execute()
                .await?,
            "Verify refused deletion changes nothing",
        )?;
        assert_eq!(
            retained_jobs
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            1
        );

        println!(
            "PASS Native company-only job discovery/deletion, foreign-ID denial, actual removal and membership revocation against an existing token/plan"
        );
        Ok(())
    })
    .await
    .expect("api_permanent_deletion failed");
}
