//! Port of `scripts/academy-course-material-http-check.mjs`.

use super::licence::{ExpectedBinding, sign_academy_licence, verify_academy_licence};
use super::rehearsal_handover::{
    TransitionActors, rehearse_course_handover, verify_licence_transitions,
};
use super::rehearsal_stack::{
    Actor, LocalStackInfo, api_request, build_http_client, create_actor, day_iso, expect_json,
    load_local_stack, rand_uuid, run_psql,
};
use super::{CliError, is_valid_edition};
use ed25519_dalek::{
    SigningKey,
    pkcs8::{EncodePrivateKey, EncodePublicKey, spki::der::pem::LineEnding},
};
use jiff::Timestamp;
use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, ORIGIN};
use sea_query::{Expr, ExprTrait, Func, OnConflict, PostgresQueryBuilder, Query};
use serde_json::{Value, json};
use std::path::Path;
use std::process::ExitCode;

async fn upload_material(
    client: &reqwest::Client,
    stack: &LocalStackInfo,
    who: &Actor,
    run_id: &str,
    client_id: &str,
    bytes: Vec<u8>,
) -> Result<reqwest::Response, CliError> {
    let boundary = format!("----LuminoviaAcademy{}", rand_uuid()?);
    let mut body = Vec::with_capacity(bytes.len() + 512);
    for (name, val) in [("academy_course_id", run_id), ("client_id", client_id)] {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{val}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"Fictional-workshop.txt\"\r\nContent-Type: text/plain\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(&bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    client
        .post(format!(
            "{}/functions/v1/files?mode=academy-material",
            stack.base_url
        ))
        .header(ORIGIN, &stack.origin)
        .header("apikey", &stack.anon_key)
        .header(AUTHORIZATION, format!("Bearer {}", who.token))
        .header(
            CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await
        .map_err(|e| CliError::new(format!("upload failed: {e}")))
}

fn prepare_installation_sql(terms: &Value) -> Result<String, CliError> {
    let id = terms["installation_id"]
        .as_str()
        .ok_or_else(|| CliError::new("missing installation_id"))?;
    let edition = terms["edition"]
        .as_str()
        .ok_or_else(|| CliError::new("missing edition"))?;
    let release = terms["release_commit"]
        .as_str()
        .ok_or_else(|| CliError::new("missing release_commit"))?;
    let terms_wire =
        serde_json::to_string(terms).map_err(|_| CliError::new("terms serialize failed"))?;
    let prov = Query::select()
        .expr(
            Func::cust("private.provision_customer_installation")
                .arg(Expr::val(id).cast_as("uuid"))
                .arg(edition),
        )
        .to_string(PostgresQueryBuilder);
    let apply = Query::select()
        .expr(
            Func::cust("private.apply_verified_installation_licence")
                .arg(Expr::val(terms_wire).cast_as("jsonb")),
        )
        .to_string(PostgresQueryBuilder);
    let access = Query::select()
        .expr(
            Func::cust("private.configure_academy_course_access")
                .arg(Expr::val(id).cast_as("uuid"))
                .arg(release)
                .arg(true),
        )
        .to_string(PostgresQueryBuilder);
    Ok(format!("begin;\n{prov};\n{apply};\n{access};\ncommit;"))
}

pub async fn run_course_material_http_check(
    cwd: &Path,
    edition: &str,
    release: &str,
) -> Result<Value, CliError> {
    if !is_valid_edition(edition) || !is_lower_hex(release, 40) {
        return Err(CliError::new(
            "Usage: luminovia-ops --academy-course-material-http-check EDITION RELEASE_SHA",
        ));
    }
    let stack = load_local_stack(cwd).await?;
    let client = build_http_client(35)?;

    let installation = rand_uuid()?;
    let now = Timestamp::now();
    let now_ms = now.as_millisecond();
    let mut terms = json!({
        "installation_id": installation,
        "edition": edition,
        "release_commit": release,
        "issued_at": day_iso(now, -20)?,
        "starts_at": day_iso(now, -10)?,
        "expires_at": day_iso(now, 20)?,
        "grace_until": day_iso(now, 30)?,
        "modules": ["lms"],
        "limits": {
            "seat_count": 10,
            "storage_bytes": 20_000_000,
            "api_requests_per_minute": 60,
        },
    });
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|_| CliError::new("csprng_failed"))?;
    let sk = SigningKey::from_bytes(&secret);
    secret.fill(0);
    let priv_pem = sk
        .to_pkcs8_pem(LineEnding::LF)
        .map_err(|_| CliError::new("academy_licence_key"))?
        .to_string();
    let pub_pem = sk
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .map_err(|_| CliError::new("academy_licence_key"))?;
    let envelope = sign_academy_licence(&terms, &priv_pem).await?;
    let verified = verify_academy_licence(
        &envelope,
        &pub_pem,
        &ExpectedBinding {
            installation_id: installation.clone(),
            edition: edition.to_owned(),
            release_commit: release.to_owned(),
        },
        Some(now_ms),
        None,
    )
    .await?;
    if verified["state"].as_str() != Some("active") {
        return Err(CliError::new("academy_licence_is_not_active"));
    }
    run_psql(&stack.project, &prepare_installation_sql(&terms)?).await?;

    let admin = create_actor(&client, &stack, "administrator", "admin").await?;
    let teacher = create_actor(&client, &stack, "teacher", "lecturer").await?;
    let learner = create_actor(&client, &stack, "learner", "participant").await?;
    let outside = create_actor(&client, &stack, "outside", "participant").await?;

    let organisation = rand_uuid()?;
    let consent = rand_uuid()?;
    let req_uuid = rand_uuid()?;
    let bootstrap_sql = format!(
        "{};\n{};\n{};",
        Query::insert()
            .into_table(("public", "organisations"))
            .columns(["id", "name"])
            .values([
                Expr::val(organisation.as_str()).cast_as("uuid"),
                "Fictional Academy".into(),
            ])
            .map_err(|_| CliError::new("sql_build_failed"))?
            .to_string(PostgresQueryBuilder),
        Query::insert()
            .into_table(("private", "company_participant_link_requests"))
            .columns([
                "id",
                "organisation_id",
                "requested_by",
                "request_id",
                "luminovia_user_id",
                "target_user_id",
                "status",
                "expires_at",
            ])
            .select_from(
                Query::select()
                    .expr(Expr::val(consent.as_str()).cast_as("uuid"))
                    .expr(Expr::val(organisation.as_str()).cast_as("uuid"))
                    .expr(Expr::val(admin.id.as_str()).cast_as("uuid"))
                    .expr(Expr::val(req_uuid.as_str()).cast_as("uuid"))
                    .column("luminovia_user_id")
                    .column("id")
                    .expr(Expr::val("accepted"))
                    .expr(
                        Expr::from(Func::cust("now")).add(Expr::val("1 day").cast_as("interval")),
                    )
                    .from(("public", "profiles"))
                    .and_where(Expr::col("id").eq(Expr::val(learner.id.as_str()).cast_as("uuid")))
                    .take(),
            )
            .map_err(|_| CliError::new("sql_build_failed"))?
            .to_string(PostgresQueryBuilder),
        Query::insert()
            .into_table(("private", "company_participant_memberships"))
            .columns([
                "organisation_id",
                "user_id",
                "status",
                "link_request_id",
                "invited_by",
                "joined_at",
            ])
            .values([
                Expr::val(organisation.as_str()).cast_as("uuid"),
                Expr::val(learner.id.as_str()).cast_as("uuid"),
                "active".into(),
                Expr::val(consent.as_str()).cast_as("uuid"),
                Expr::val(admin.id.as_str()).cast_as("uuid"),
                Func::cust("now").into(),
            ])
            .map_err(|_| CliError::new("sql_build_failed"))?
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .to_string(PostgresQueryBuilder),
    );
    run_psql(&stack.project, &bootstrap_sql).await?;

    let run_id = rehearse_course_handover(
        &client,
        &stack,
        &organisation,
        &admin,
        &teacher,
        &learner,
        &outside,
    )
    .await?;

    let bytes =
        b"Fictional Academy worksheet \xe2\x80\x94 validation and exact delivery.\n".to_vec();
    let request_id = rand_uuid()?;
    expect_json(
        upload_material(
            &client,
            &stack,
            &outside,
            &run_id,
            &rand_uuid()?,
            bytes.clone(),
        )
        .await?,
        403,
        Some("upload_not_allowed"),
    )
    .await?;
    expect_json(
        upload_material(
            &client,
            &stack,
            &teacher,
            &run_id,
            &rand_uuid()?,
            vec![65, 0, 66],
        )
        .await?,
        415,
        Some("unsupported_type"),
    )
    .await?;
    expect_json(
        upload_material(
            &client,
            &stack,
            &teacher,
            &run_id,
            &rand_uuid()?,
            vec![97; 10 * 1024 * 1024 + 1],
        )
        .await?,
        413,
        Some("file_size"),
    )
    .await?;
    let initial = expect_json(
        upload_material(
            &client,
            &stack,
            &teacher,
            &run_id,
            &request_id,
            bytes.clone(),
        )
        .await?,
        200,
        None,
    )
    .await?;
    let document = &initial["document"];
    if document["status"].as_str() != Some("clean") {
        return Err(CliError::new("Expected clean document status"));
    }
    let retry_upload = expect_json(
        upload_material(
            &client,
            &stack,
            &teacher,
            &run_id,
            &request_id,
            bytes.clone(),
        )
        .await?,
        200,
        None,
    )
    .await?;
    if retry_upload != initial {
        return Err(CliError::new("Upload retry mismatch"));
    }
    expect_json(
        upload_material(
            &client,
            &stack,
            &teacher,
            &run_id,
            &request_id,
            b"Different worksheet\n".to_vec(),
        )
        .await?,
        409,
        Some("idempotency_conflict"),
    )
    .await?;

    let digest = sha256_hex(&bytes);
    let version_id = document["current_version_id"]
        .as_str()
        .ok_or_else(|| CliError::new("missing current_version_id"))?;
    let prov_sql = Query::select()
        .expr(
            Func::cust("jsonb_build_object")
                .arg("document")
                .arg(Expr::col("document_id"))
                .arg("status")
                .arg(Expr::col("status"))
                .arg("sha256")
                .arg(Expr::col("sha256"))
                .arg("scanner")
                .arg(Expr::col("scanner_version"))
                .arg("path")
                .arg(Expr::col("object_path")),
        )
        .from(("public", "document_versions"))
        .and_where(Expr::col("id").eq(Expr::val(version_id).cast_as("uuid")))
        .to_string(PostgresQueryBuilder);
    let prov: Value = serde_json::from_str(&run_psql(&stack.project, &prov_sql).await?)
        .map_err(|_| CliError::new("Invalid provenance JSON"))?;
    if prov["document"] != document["id"]
        || prov["status"].as_str() != Some("clean")
        || prov["sha256"].as_str() != Some(digest.as_str())
        || prov["scanner"].as_str() != Some("Academy file validation v1 (no malware scan)")
    {
        return Err(CliError::new("Provenance mismatch"));
    }

    let publish_body = json!({
        "p_run_id": run_id,
        "p_action": "resource_share",
        "p_id": version_id,
        "p_audience": "participants",
        "p_category": "material",
    });
    let (pub1, pub2) = tokio::try_join!(
        api_request(
            &client,
            &stack,
            reqwest::Method::POST,
            "/rest/v1/rpc/academy_course_material_action",
            Some(&teacher),
            Some(&publish_body),
        ),
        api_request(
            &client,
            &stack,
            reqwest::Method::POST,
            "/rest/v1/rpc/academy_course_material_action",
            Some(&teacher),
            Some(&publish_body),
        ),
    )?;
    let resource = expect_json(pub1, 200, None).await?;
    if expect_json(pub2, 200, None).await? != resource {
        return Err(CliError::new("Concurrent publish mismatch"));
    }
    let resource_id = resource["id"]
        .as_str()
        .ok_or_else(|| CliError::new("missing resource id"))?;

    let download = |who: Option<&Actor>| {
        let client = client.clone();
        let stack = stack.clone();
        let body = json!({ "kind": "resource", "id": resource_id });
        let who_owned = who.cloned();
        async move {
            api_request(
                &client,
                &stack,
                reqwest::Method::POST,
                "/functions/v1/course-documents",
                who_owned.as_ref(),
                Some(&body),
            )
            .await
        }
    };
    expect_json(download(None).await?, 401, Some("authentication_required")).await?;
    expect_json(
        download(Some(&outside)).await?,
        403,
        Some("document_unavailable"),
    )
    .await?;
    let delivered = download(Some(&learner)).await?;
    if delivered.status().as_u16() != 200 {
        return Err(CliError::new("Authorized download failed"));
    }
    let cc = delivered
        .headers()
        .get("cache-control")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let cd = delivered
        .headers()
        .get("content-disposition")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !cc.contains("no-store") || !cd.starts_with("attachment;") {
        return Err(CliError::new("Download headers mismatch"));
    }
    let got_bytes = delivered
        .bytes()
        .await
        .map_err(|_| CliError::new("Read download bytes failed"))?;
    if got_bytes.as_ref() != bytes.as_slice() {
        return Err(CliError::new("Downloaded bytes mismatch"));
    }

    let obj_path = prov["path"]
        .as_str()
        .ok_or_else(|| CliError::new("missing object_path"))?;
    let raw_storage = client
        .get(format!(
            "{}/storage/v1/object/portal-clean/{obj_path}",
            stack.base_url
        ))
        .header("apikey", &stack.anon_key)
        .header(AUTHORIZATION, format!("Bearer {}", learner.token))
        .send()
        .await
        .map_err(|_| CliError::new("raw storage probe failed"))?;
    let raw_storage_status = raw_storage.status().as_u16();
    if !matches!(raw_storage_status, 400 | 401 | 403 | 404) {
        return Err(CliError::new(format!(
            "Raw Storage access was not denied: HTTP {raw_storage_status}"
        )));
    }

    let corrupt = client
        .put(format!(
            "{}/storage/v1/object/portal-clean/{obj_path}",
            stack.base_url
        ))
        .header("apikey", &stack.service_role_key)
        .header(AUTHORIZATION, format!("Bearer {}", stack.service_role_key))
        .header(CONTENT_TYPE, "text/plain")
        .body("Fictional wrong version.")
        .send()
        .await
        .map_err(|_| CliError::new("corrupt fixture upload failed"))?;
    if !corrupt.status().is_success() {
        return Err(CliError::new(
            "Failed to replace disposable storage fixture",
        ));
    }
    expect_json(
        download(Some(&learner)).await?,
        503,
        Some("document_integrity_failed"),
    )
    .await?;

    let withdrawn = api_request(
        &client,
        &stack,
        reqwest::Method::POST,
        "/rest/v1/rpc/academy_course_material_action",
        Some(&teacher),
        Some(&json!({
            "p_run_id": run_id,
            "p_action": "resource_remove",
            "p_id": resource_id,
        })),
    )
    .await?;
    if withdrawn.status().as_u16() != 200 {
        return Err(CliError::new("Withdraw resource failed"));
    }
    expect_json(
        download(Some(&learner)).await?,
        403,
        Some("document_unavailable"),
    )
    .await?;

    verify_licence_transitions(
        &client,
        &stack,
        &run_id,
        &TransitionActors {
            admin: &admin,
            learner: &learner,
            outside: &outside,
        },
        &mut terms,
        now,
    )
    .await?;

    Ok(json!({
        "edition": edition,
        "release": release,
        "sha256": digest,
        "raw_storage_status": raw_storage_status,
        "checks": [
            "native_course_draft_retry",
            "publication_requires_assigned_instructor",
            "native_publication_and_enrolment",
            "scoped_course_progress_and_retry",
            "academy_format_verification",
            "exact_http_bytes",
            "same_request_retry",
            "different_bytes_conflict",
            "size_limit",
            "invalid_format_denied",
            "concurrent_publication",
            "signed_out_denied",
            "outside_course_denied",
            "raw_storage_denied",
            "altered_storage_denied",
            "same_token_revoked",
            "native_package_downgrade_and_reactivation",
            "native_standard_grace_and_expiry",
        ],
    }))
}

pub async fn run_course_material_http_check_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --academy-course-material-http-check EDITION RELEASE_SHA");
        return ExitCode::SUCCESS;
    }
    let [edition, release] = args else {
        eprintln!("Usage: luminovia-ops --academy-course-material-http-check EDITION RELEASE_SHA");
        return ExitCode::FAILURE;
    };
    let Ok(cwd) = std::env::current_dir() else {
        eprintln!("cwd unavailable");
        return ExitCode::FAILURE;
    };
    match run_course_material_http_check(&cwd, edition, release).await {
        Ok(receipt) => {
            println!("{receipt}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
