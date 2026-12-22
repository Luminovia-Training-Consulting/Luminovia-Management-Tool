//! Ported from `scripts/avatars-api-check.mjs`.
//! Real Auth/HTTP checks for validated avatars and current viewing permissions.
//! Separate fictional identities verify actual API results and denied access;
//! responses are not browser mocks.

use std::io::Write;
use std::sync::{Arc, Mutex};

use flate2::{Compression, write::ZlibEncoder};
use jiff::{SignedDuration, Timestamp};
use reqwest::Method;
use reqwest::header::{CACHE_CONTROL, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::academy::format_utc_millis;
use crate::qa::api::{
    ApiFixture, TestActor, checked, multipart_body, test_actor_headers, with_api_fixture,
};
use crate::qa::util::{QaError, random_uuid, sha256_hex};

fn resolve_origin(fixture: &ApiFixture) -> String {
    if let Ok(raw) = std::env::var("E2E_BASE_URL")
        && let Ok(parsed) = url::Url::parse(&raw)
    {
        return parsed.origin().ascii_serialization();
    }
    fixture.recovery_endpoints.app_origin.clone()
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                0xedb8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn make_rgba_png(
    width: u32,
    height: u32,
    rgba: [u8; 4],
    extra_chunk: Option<(&[u8; 4], &[u8])>,
) -> Result<Vec<u8>, QaError> {
    let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_png_chunk(&mut out, b"IHDR", &ihdr);
    if let Some((chunk_type, chunk_data)) = extra_chunk {
        push_png_chunk(&mut out, chunk_type, chunk_data);
    }
    // Each scanline is a filter-type-0 byte followed by `width` RGBA pixels.
    let mut row = Vec::with_capacity(1 + width as usize * 4);
    row.push(0);
    row.extend_from_slice(&rgba.repeat(width as usize));
    let raw = row.repeat(height as usize);
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&raw)?;
    let compressed = encoder.finish()?;
    push_png_chunk(&mut out, b"IDAT", &compressed);
    push_png_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

/// Minimal structurally valid 1x1 JPEG bytes (SOI + APP0 JFIF + SOF0 + EOI)
/// for testing non-PNG rejection in `/functions/v1/files`.
fn minimal_jpeg_bytes() -> Vec<u8> {
    vec![
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01,
        0x01, 0x11, 0x00, 0xff, 0xd9,
    ]
}

#[tokio::test]
async fn api_avatars() {
    if !qa::require_portal_test_mode("api_avatars") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let origin = resolve_origin(&fixture);
        let users = Arc::new(Mutex::new(Vec::<String>::new()));
        let org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let course_created = Arc::new(Mutex::new(false));

        let identity = |role: &str| {
            let fixture = Arc::clone(&fixture);
            let users = Arc::clone(&users);
            let role = role.to_owned();
            async move {
                let idx = {
                    let guard = users.lock().expect("users mutex");
                    guard.len()
                };
                let who = fixture.actor(&format!("avatar-{role}-{idx}"), &role).await?;
                {
                    let mut guard = users.lock().expect("users mutex");
                    guard.push(who.id.clone());
                }
                Ok::<TestActor, QaError>(who)
            }
        };

        let request_files = |who: &TestActor, body: Value| {
            let who = who.clone();
            let origin = origin.clone();
            async move {
                let mut headers = test_actor_headers(&who, &origin)?;
                headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
                let payload = serde_json::to_vec(&body)?;
                who.client
                    .request_raw(Method::POST, "/functions/v1/files", headers, Some(payload))
                    .await
            }
        };

        let upload = |who: &TestActor, bytes: &[u8], mime: &str, name: &str| {
            let who = who.clone();
            let origin = origin.clone();
            let bytes = bytes.to_vec();
            let mime = mime.to_owned();
            let name = name.to_owned();
            async move {
                let boundary = format!("----qa-avatar-{}", random_uuid());
                let client_id = random_uuid();
                let body = multipart_body(
                    &boundary,
                    &[
                        ("scope", "personal"),
                        ("kind", "avatar"),
                        ("client_id", &client_id),
                    ],
                    &[("file", &name, &mime, &bytes)],
                );
                let mut headers = test_actor_headers(&who, &origin)?;
                headers.insert(
                    CONTENT_TYPE,
                    HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
                        .map_err(|e| QaError::new(format!("Invalid content-type: {e}")))?,
                );
                let (status, _, resp_bytes) = who
                    .client
                    .request_raw(Method::POST, "/functions/v1/files", headers, Some(body))
                    .await?;
                let parsed: Value = serde_json::from_slice(&resp_bytes)?;
                Ok::<(u16, Value), QaError>((status, parsed))
            }
        };

        {
            let service = fixture.service.clone();
            let fixture_ref = Arc::clone(&fixture);
            let users = Arc::clone(&users);
            let course_created = Arc::clone(&course_created);
            let org = org.clone();
            let template = template.clone();
            let run = run.clone();
            let job = job.clone();
            let claim = claim.clone();
            fixture.defer(async move {
                let user_ids = {
                    let guard = users.lock().expect("users mutex");
                    guard.clone()
                };
                if !user_ids.is_empty() {
                    let user_refs: Vec<&str> = user_ids.iter().map(String::as_str).collect();
                    checked(
                        service
                            .from("profile_avatars")
                            .delete()
                            .in_list("user_id", &user_refs)
                            .execute()
                            .await?,
                        "Clean scoped avatar pointers",
                    )?;
                    let docs = checked(
                        service
                            .from("documents")
                            .select("id")
                            .in_list("owner_id", &user_refs)
                            .execute()
                            .await?,
                        "List scoped documents",
                    )?;
                    let ids: Vec<String> = docs
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|d| d["id"].as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    if !ids.is_empty() {
                        let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
                        let versions = checked(
                            service
                                .from("document_versions")
                                .select("object_path")
                                .in_list("document_id", &id_refs)
                                .execute()
                                .await?,
                            "Scoped avatar objects",
                        )?;
                        let paths: Vec<String> = versions
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v["object_path"].as_str().map(str::to_owned))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                        if !path_refs.is_empty() {
                            checked(
                                service.storage_remove("portal-clean", &path_refs).await?,
                                "Clean scoped image bytes",
                            )?;
                            checked(
                                service
                                    .storage_remove("portal-quarantine", &path_refs)
                                    .await?,
                                "Clean scoped quarantine bytes",
                            )?;
                        }
                        checked(
                            service
                                .from("documents")
                                .update(json!({ "current_version_id": Value::Null }))
                                .in_list("id", &id_refs)
                                .execute()
                                .await?,
                            "Release scoped pointers",
                        )?;
                        checked(
                            service
                                .from("document_versions")
                                .delete()
                                .in_list("document_id", &id_refs)
                                .execute()
                                .await?,
                            "Clean scoped image versions",
                        )?;
                        checked(
                            service
                                .from("documents")
                                .delete()
                                .in_list("id", &id_refs)
                                .execute()
                                .await?,
                            "Clean scoped image documents",
                        )?;
                    }
                }
                let created = *course_created.lock().expect("course_created mutex");
                if created {
                    checked(
                        service
                            .from("course_enrolments")
                            .delete()
                            .eq("course_run_id", &run)
                            .execute()
                            .await?,
                        "Clean enrolment",
                    )?;
                    checked(
                        service
                            .from("job_claims")
                            .delete()
                            .eq("id", &claim)
                            .execute()
                            .await?,
                        "Clean claim",
                    )?;
                    checked(
                        service.from("jobs").delete().eq("id", &job).execute().await?,
                        "Clean job",
                    )?;
                    checked(
                        service
                            .from("course_sessions")
                            .delete()
                            .eq("course_run_id", &run)
                            .execute()
                            .await?,
                        "Clean intervals",
                    )?;
                    checked(
                        service
                            .from("course_runs")
                            .delete()
                            .eq("id", &run)
                            .execute()
                            .await?,
                        "Clean course",
                    )?;
                    checked(
                        service
                            .from("course_templates")
                            .delete()
                            .eq("id", &template)
                            .execute()
                            .await?,
                        "Clean template",
                    )?;
                    checked(
                        service
                            .from("client_organisation_memberships")
                            .delete()
                            .eq("organisation_id", &org)
                            .execute()
                            .await?,
                        "Clean client scope",
                    )?;
                    fixture_ref
                        .sql(&format!(
                            "delete from private.company_premium_audit where organisation_id='{org}'"
                        ))
                        .await?;
                    checked(
                        service
                            .from("organisations")
                            .delete()
                            .eq("id", &org)
                            .execute()
                            .await?,
                        "Clean org",
                    )?;
                }
                Ok(())
            });
        }

        let teacher = identity("lecturer").await?;
        let peer = identity("lecturer").await?;
        let admin = identity("admin").await?;
        let learner = identity("participant").await?;
        let outsider = identity("participant").await?;
        let customer = identity("client").await?;
        fixture.password_only(&admin.client).await?;

        let png = make_rgba_png(40, 40, [30, 70, 180, 255], None)?;
        let jpeg = minimal_jpeg_bytes();
        let metadata = make_rgba_png(
            40,
            40,
            [30, 70, 180, 255],
            Some((b"tEXt", b"Comment\0Fictional EXIF metadata")),
        )?;
        let oversized = make_rgba_png(513, 1, [255, 0, 0, 255], None)?;

        assert_eq!(
            upload(&teacher, &jpeg, "image/jpeg", "avatar.jpg").await?.0,
            400,
            "API avatars require the documented canonical PNG"
        );
        assert_eq!(
            upload(&teacher, &metadata, "image/png", "avatar.png")
                .await?
                .0,
            400,
            "Embedded EXIF/profile metadata is rejected server-side"
        );
        assert_eq!(
            upload(&teacher, &oversized, "image/png", "avatar.png")
                .await?
                .0,
            400,
            "Image dimensions are checked before scan/storage reservation"
        );

        let (stored_status, stored_body) = upload(&teacher, &png, "image/png", "avatar.png").await?;
        assert_eq!(stored_status, 200, "{stored_body}");
        let doc = &stored_body["document"];
        let doc_id = doc["id"]
            .as_str()
            .ok_or_else(|| QaError::new("stored document missing id"))?;
        let current_version_id = doc["current_version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("stored document missing current_version_id"))?;
        let version = checked(
            teacher
                .client
                .from("document_versions")
                .select("*")
                .eq("id", current_version_id)
                .single()
                .execute()
                .await?,
            "Read own actual format-validated image version",
        )?;
        assert_eq!(
            version["scanner_version"],
            "Luminovia file format validation v1"
        );
        assert_eq!(version["sha256"], json!(sha256_hex(&png)));
        checked(
            teacher
                .client
                .rpc("set_profile_avatar", json!({ "p_version_id": version["id"] }))
                .await?,
            "Select exact clean image",
        )?;
        let profile = checked(
            peer.client
                .rpc("profile_avatar", json!({ "p_user_id": teacher.id }))
                .await?,
            "Allowed peer selected reference",
        )?;
        assert_eq!(profile["version_id"], version["id"]);
        let mut profile_keys: Vec<String> = profile
            .as_object()
            .ok_or_else(|| QaError::new("profile_avatar must return object"))?
            .keys()
            .cloned()
            .collect();
        profile_keys.sort();
        assert_eq!(profile_keys, vec!["updated_at", "version_id"]);

        for who in [&peer, &admin] {
            let (status, resp_headers, resp_bytes) = request_files(
                who,
                json!({
                    "action": "avatar",
                    "user_id": teacher.id,
                }),
            )
            .await?;
            assert_eq!(status, 200);
            assert_eq!(resp_bytes, png);
            assert_eq!(
                resp_headers
                    .get(CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok()),
                Some("image/png")
            );
            assert!(
                resp_headers
                    .get(CACHE_CONTROL)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|v| v.contains("no-store"))
            );
            assert_eq!(
                checked(
                    who.client
                        .from("documents")
                        .select("id")
                        .eq("id", doc_id)
                        .execute()
                        .await?,
                    "Personal metadata remains private",
                )?,
                json!([])
            );
            let (dl_status, _, _) = request_files(
                who,
                json!({ "action": "download", "id": doc_id }),
            )
            .await?;
            assert_eq!(
                dl_status, 403,
                "Avatar access cannot download personal document versions"
            );
        }

        let object_path = version["object_path"]
            .as_str()
            .ok_or_else(|| QaError::new("version missing object_path"))?;
        let (peer_dl_status, _) = peer
            .client
            .storage_download("portal-clean", object_path)
            .await?;
        assert!(peer_dl_status >= 400);

        let signed = teacher
            .client
            .request_json(
                Method::POST,
                &format!("/storage/v1/object/sign/portal-clean/{object_path}"),
                None,
                None,
                Some(json!({ "expiresIn": 60 })),
            )
            .await?;
        assert!(signed.error.is_some());

        assert_eq!(
            request_files(
                &outsider,
                json!({ "action": "avatar", "user_id": teacher.id }),
            )
            .await?
            .0,
            403
        );
        assert!(
            peer.client
                .rpc("set_profile_avatar", json!({ "p_version_id": version["id"] }))
                .await?
                .error
                .is_some(),
            "Cannot select another owner image"
        );

        *course_created.lock().expect("course_created mutex") = true;
        checked(
            fixture
                .service
                .from("organisations")
                .insert(json!({ "id": org, "name": format!("Fictional avatar academy {org}") }))
                .execute()
                .await?,
            "Create scoped org",
        )?;
        checked(
            fixture
                .service
                .from("course_templates")
                .insert(json!({ "id": template, "title": format!("Fictional avatar course {template}") }))
                .execute()
                .await?,
            "Create scoped template",
        )?;
        checked(
            fixture
                .service
                .from("course_runs")
                .insert(json!({
                    "id": run,
                    "template_id": template,
                    "organisation_id": org,
                    "published": false,
                }))
                .execute()
                .await?,
            "Create scoped course",
        )?;
        let now = Timestamp::now();
        let starts = format_utc_millis(
            (now.checked_sub(SignedDuration::from_hours(48))
                .map_err(|e| QaError::new(format!("Timestamp sub failed: {e}")))?
                .as_nanosecond()
                / 1_000_000) as i64,
        )?;
        let ends = format_utc_millis(
            (now.checked_sub(SignedDuration::from_hours(24))
                .map_err(|e| QaError::new(format!("Timestamp sub failed: {e}")))?
                .as_nanosecond()
                / 1_000_000) as i64,
        )?;
        checked(
            fixture
                .service
                .from("course_sessions")
                .insert(json!({ "course_run_id": run, "starts_at": starts, "ends_at": ends }))
                .execute()
                .await?,
            "Scoped course interval",
        )?;
        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": job,
                    "course_run_id": run,
                    "title": "Fictional avatar assignment",
                    "customer_name": "Fictional academy",
                    "delivery_type": "online",
                    "time_zone": "Europe/Berlin",
                    "status": "filled",
                    "amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "total_amount": 100,
                    "terms": "Fictional terms",
                }))
                .execute()
                .await?,
            "Scoped job",
        )?;
        checked(
            fixture
                .service
                .from("job_claims")
                .insert(json!({
                    "id": claim,
                    "job_id": job,
                    "lecturer_id": teacher.id,
                    "idempotency_key": random_uuid(),
                    "amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "total_amount": 100,
                    "terms": "Fictional terms",
                    "terms_version": 1,
                }))
                .execute()
                .await?,
            "Scoped accepted assignment",
        )?;

        let completed_enrolment = json!({
            "p_course_run_id": run,
            "p_user_id": learner.id,
            "p_status": "completed",
        });
        let denied_without_link = admin
            .client
            .rpc("manage_course_enrolment", completed_enrolment.clone())
            .await?;
        assert_eq!(denied_without_link.error_code(), Some("42501"));
        assert!(
            denied_without_link
                .error
                .as_ref()
                .is_some_and(|e| e.message.contains("Active company participant required"))
        );

        let premium = checked(
            admin
                .client
                .rpc(
                    "set_company_premium",
                    json!({
                        "p_organisation_id": org,
                        "p_enabled": true,
                        "p_expected_version": 0,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "Enable Premium for the fictional organisation only",
        )?;
        assert_eq!(premium["enabled"], json!(true));

        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": customer.id,
                        "p_organisation_id": org,
                        "p_remove": false,
                    }),
                )
                .await?,
            "Explicit client org",
        )?;
        assert_eq!(
            admin
                .client
                .rpc("manage_course_enrolment", completed_enrolment.clone())
                .await?
                .error_code(),
            Some("42501"),
            "Premium does not replace participant consent"
        );
        let learner_profile = checked(
            fixture
                .service
                .from("profiles")
                .select("luminovia_user_id")
                .eq("id", &learner.id)
                .single()
                .execute()
                .await?,
            "Read only the fictional learner's public identifier",
        )?;
        checked(
            customer
                .client
                .rpc(
                    "request_company_participant_link",
                    json!({
                        "p_organisation_id": org,
                        "p_luminovia_user_id": learner_profile["luminovia_user_id"],
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "Request the company-scoped participant link",
        )?;
        let invitations = checked(
            learner
                .client
                .rpc_empty("my_company_participant_invitations")
                .await?,
            "Read the invited participant's own pending link",
        )?;
        let invitation = invitations
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|row| row["organisation_id"].as_str() == Some(org.as_str()))
            })
            .ok_or_else(|| QaError::new("missing company participant invitation"))?;
        let accepted = checked(
            learner
                .client
                .rpc(
                    "accept_company_participant_invitation",
                    json!({
                        "p_organisation_id": org,
                        "p_expected_version": invitation["version"],
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "Accept the exact organisation invitation as the participant",
        )?;
        assert_eq!(accepted["status"], "accepted");

        checked(
            admin
                .client
                .rpc("manage_course_enrolment", completed_enrolment)
                .await?,
            "Record completed enrolment after the verified participant link",
        )?;
        assert_eq!(
            request_files(
                &learner,
                json!({ "action": "avatar", "user_id": teacher.id }),
            )
            .await?
            .0,
            403,
            "Historical enrolment does not grant operational access to retired participant accounts"
        );
        assert_eq!(
            request_files(
                &customer,
                json!({ "action": "avatar", "user_id": teacher.id }),
            )
            .await?
            .0,
            200,
            "Current organisation membership grants only the scoped avatar projection"
        );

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
            "Revoke enrolment",
        )?;
        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": customer.id,
                        "p_organisation_id": org,
                        "p_remove": true,
                    }),
                )
                .await?,
            "Revoke organisation",
        )?;
        for who in [&learner, &customer] {
            assert_eq!(
                request_files(who, json!({ "action": "avatar", "user_id": teacher.id }))
                    .await?
                    .0,
                403,
                "Old actor/session cannot reuse avatar access after revoke"
            );
        }

        let tinted = make_rgba_png(40, 40, [30, 180, 70, 255], None)?;
        let (rep_status, rep_body) = upload(&teacher, &tinted, "image/png", "avatar.png").await?;
        assert_eq!(rep_status, 200);
        checked(
            teacher
                .client
                .rpc(
                    "set_profile_avatar",
                    json!({ "p_version_id": rep_body["document"]["current_version_id"] }),
                )
                .await?,
            "Select replacement",
        )?;
        let (next_status, _, next_bytes) = request_files(
            &peer,
            json!({ "action": "avatar", "user_id": teacher.id }),
        )
        .await?;
        assert_eq!(next_status, 200);
        assert_ne!(next_bytes, png);

        checked(
            teacher
                .client
                .rpc("set_profile_avatar", json!({ "p_version_id": Value::Null }))
                .await?,
            "Remove selected picture",
        )?;
        assert_eq!(
            request_files(
                &peer,
                json!({ "action": "avatar", "user_id": teacher.id }),
            )
            .await?
            .0,
            404
        );

        checked(
            teacher
                .client
                .rpc("set_profile_avatar", json!({ "p_version_id": version["id"] }))
                .await?,
            "Restore known clean version",
        )?;
        checked(
            admin
                .client
                .rpc(
                    "set_user_active",
                    json!({
                        "p_user_id": teacher.id,
                        "p_active": false,
                    }),
                )
                .await?,
            "Suspend owner",
        )?;
        assert_eq!(
            request_files(
                &peer,
                json!({ "action": "avatar", "user_id": teacher.id }),
            )
            .await?
            .0,
            403
        );
        let (suspended_status, _, suspended_body) = request_files(
            &teacher,
            json!({ "action": "avatar", "user_id": teacher.id }),
        )
        .await?;
        assert!(
            matches!(suspended_status, 401 | 403),
            "expected 401 or 403 for suspended teacher avatar request, got {suspended_status}"
        );
        assert!(
            !suspended_body.starts_with(b"\x89PNG"),
            "suspended teacher avatar response leaked PNG bytes"
        );

        println!(
            "PASS: actual Auth/password-only authentication/Edge/Storage/file format validation avatars: bounded metadata-free PNG, exact clean bytes/hash, peer profile projection without personal document/storage bypass, own replacement/removal, scoped learner/client access and immediate revocation/suspension."
        );
        let _: HeaderMap = HeaderMap::new();
        Ok(())
    })
    .await
    .expect("api_avatars failed");
}
