//! Port of `scripts/academy-swagger-http-check.mjs`.

use super::rehearsal_stack::{build_http_client, load_local_stack, run_psql};
use super::rehearsal_swagger_js::{
    SWAGGER_BROWSER_MATRIX_SCRIPT, checked_json, create_participant, jwt_exp, req,
};
use super::{CliError, is_valid_edition, repo_root, run_clean_cmd};
use jiff::Timestamp;
use luminovia_backend::identifiers::{is_uuid_any_case, random_uuid_v4};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

const OWN_PATH: &str = "/rest/v1/rpc/academy_personal_settings";
const OWN_ALIAS_PATH: &str = "/functions/v1/portal-api/v1/academy_personal_settings";
const AUDIT_PATH: &str = "/rest/v1/rpc/admin_audit_events";

pub async fn run_swagger_http_check(cwd: &Path, edition: &str) -> Result<Value, CliError> {
    if !is_valid_edition(edition) {
        return Err(CliError::new(
            "Usage: luminovia-ops --academy-swagger-http-check EDITION",
        ));
    }
    let stack = load_local_stack(cwd).await?;
    let client = build_http_client(12)?;
    let root = repo_root()?;

    let caps = checked_json(
        req(
            &client,
            &stack,
            reqwest::Method::GET,
            "/rest/v1/rpc/installation_capabilities",
            None,
            None,
        )
        .await?,
        200,
        "Public Academy identity",
    )
    .await?;
    if caps["edition"].as_str() != Some(edition)
        || caps["licence_status"].as_str() != Some("active")
    {
        return Err(CliError::new("Unexpected Academy identity capabilities"));
    }
    let installation_id = caps["installation_id"]
        .as_str()
        .filter(|s| is_uuid_any_case(s))
        .ok_or_else(|| CliError::new("Invalid installation_id UUID"))?
        .to_owned();

    let (email, password, participant) = create_participant(
        &client,
        &stack.base_url,
        &stack.service_role_key,
        &stack.project,
        "transport",
    )
    .await?;
    let alias = format!(
        "swagger-{}",
        &random_uuid_v4().map_err(|_| CliError::new("uuid_failed"))?[..8]
    );
    let sign_in = |identifier: &str| {
        let client = client.clone();
        let stack = stack.clone();
        let body = json!({ "identifier": identifier, "password": password });
        async move {
            req(
                &client,
                &stack,
                reqwest::Method::POST,
                "/functions/v1/human-login",
                None,
                Some(&body),
            )
            .await
        }
    };
    let initial = checked_json(sign_in(&email).await?, 200, "Email sign-in").await?;
    let initial_tok = initial["access_token"]
        .as_str()
        .ok_or_else(|| CliError::new("Missing access_token"))?;
    checked_json(
        req(
            &client,
            &stack,
            reqwest::Method::POST,
            "/rest/v1/rpc/academy_save_display_name",
            Some(initial_tok),
            Some(&json!({ "p_display_name": "Fictional Swagger lecturer" })),
        )
        .await?,
        200,
        "Save own display name",
    )
    .await?;
    if sign_in(&alias.to_ascii_uppercase())
        .await?
        .status()
        .as_u16()
        != 401
    {
        return Err(CliError::new("Alias sign-in should be rejected"));
    }
    let aliased = checked_json(
        sign_in(&email.to_ascii_uppercase()).await?,
        200,
        "Case-insensitive email login",
    )
    .await?;
    let aliased_tok = aliased["access_token"]
        .as_str()
        .ok_or_else(|| CliError::new("Missing aliased access_token"))?
        .to_owned();
    let native_user = checked_json(
        req(
            &client,
            &stack,
            reqwest::Method::GET,
            "/auth/v1/user",
            Some(&aliased_tok),
            None,
        )
        .await?,
        200,
        "Native Auth confirms identity",
    )
    .await?;
    if native_user["id"].as_str() != Some(participant.as_str()) {
        return Err(CliError::new("Native Auth identity mismatch"));
    }

    let directory = cwd.join("academy-swagger");
    fs::create_dir_all(&directory).map_err(|_| CliError::new("mkdir academy-swagger failed"))?;
    for icon in [
        "icon-192.png",
        "icon-512.png",
        "maskable-512.png",
        "apple-touch-icon.png",
    ] {
        fs::copy(
            root.join("frontend/public/icons").join(icon),
            directory.join(icon),
        )
        .map_err(|_| CliError::new("copy icon failed"))?;
    }
    let brand_name = "Fictional Academy";
    let brand_file = directory.join("brand.json");
    let brand_json = json!({
        "edition": edition,
        "installationId": installation_id,
        "name": brand_name,
        "shortName": "Academy",
        "defaultLanguage": "de",
        "defaultTheme": "light",
        "themeColor": "#172b4b",
        "files": {
            "logo": "icon-192.png",
            "icon192": "icon-192.png",
            "icon512": "icon-512.png",
            "maskable512": "maskable-512.png",
            "appleTouchIcon": "apple-touch-icon.png",
        },
    });
    fs::write(&brand_file, brand_json.to_string())
        .map_err(|_| CliError::new("write brand.json failed"))?;
    let out_dir = directory.join("dist");
    let frontend_dir = root.join("frontend");
    let nuxt_bin = frontend_dir.join(if cfg!(windows) {
        "node_modules/.bin/nuxt.cmd"
    } else {
        "node_modules/.bin/nuxt"
    });
    let path_env = std::env::var("PATH").unwrap_or_default();
    let (nuxt_status, _, nuxt_err) = run_clean_cmd(
        &nuxt_bin,
        &["generate"],
        Some(&frontend_dir),
        &[
            ("PATH", &path_env),
            ("NUXT_PUBLIC_SUPABASE_URL", &stack.base_url),
            ("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", &stack.anon_key),
            ("NUXT_PUBLIC_INSTALLATION_EDITION", edition),
            ("NUXT_PUBLIC_INSTALLATION_ID", &installation_id),
        ],
        None,
        180_000,
    )
    .await?;
    if nuxt_status != 0 {
        return Err(CliError::new(format!(
            "nuxt generate failed: {}",
            String::from_utf8_lossy(&nuxt_err)
        )));
    }
    let generated_dir = frontend_dir.join(".output/public");
    if out_dir.exists() {
        fs::remove_dir_all(&out_dir).map_err(|_| CliError::new("remove dist dir failed"))?;
    }
    fn copy_tree(src: &Path, dst: &Path) -> Result<(), CliError> {
        fs::create_dir_all(dst).map_err(|_| CliError::new("create dist dir failed"))?;
        for entry in fs::read_dir(src).map_err(|_| CliError::new("read generated dir failed"))? {
            let entry = entry.map_err(|_| CliError::new("iterate generated dir failed"))?;
            let path = entry.path();
            let target = dst.join(entry.file_name());
            let meta = fs::symlink_metadata(&path)
                .map_err(|_| CliError::new("stat generated entry failed"))?;
            if meta.is_dir() {
                copy_tree(&path, &target)?;
            } else if meta.is_file() {
                fs::copy(&path, &target)
                    .map_err(|_| CliError::new("copy generated file failed"))?;
            }
        }
        Ok(())
    }
    copy_tree(&generated_dir, &out_dir)?;
    let catalogue = crate::ops::academy_a::contract::build_catalogue(
        &stack.base_url,
        Some(&installation_id),
        edition,
        brand_name,
        None,
    )
    .map_err(|e| CliError::new(format!("build_catalogue failed: {e}")))?;
    let openapi = catalogue["api"].clone();
    fs::create_dir_all(out_dir.join("api")).map_err(|_| CliError::new("create api dir failed"))?;
    fs::write(
        out_dir.join("api/openapi.json"),
        serde_json::to_vec_pretty(&openapi)
            .map_err(|_| CliError::new("serialize openapi.json failed"))?,
    )
    .map_err(|_| CliError::new("write api/openapi.json failed"))?;
    if openapi["info"]["title"].as_str() != Some("Fictional Academy API")
        || openapi["paths"][AUDIT_PATH]["post"]["responses"]["403"].is_null()
    {
        return Err(CliError::new("Unexpected OpenAPI metadata"));
    }
    let own_schema = openapi["paths"][OWN_PATH]["post"]["responses"]["200"]["content"]
        ["application/json"]["schema"]
        .clone();
    let direct = checked_json(
        req(
            &client,
            &stack,
            reqwest::Method::POST,
            OWN_PATH,
            Some(&aliased_tok),
            Some(&json!({})),
        )
        .await?,
        200,
        "Native scoped settings",
    )
    .await?;
    let gateway = checked_json(
        req(
            &client,
            &stack,
            reqwest::Method::GET,
            OWN_ALIAS_PATH,
            Some(&aliased_tok),
            None,
        )
        .await?,
        200,
        "Exact settings through HTTP alias",
    )
    .await?;
    if gateway != direct {
        return Err(CliError::new("Gateway alias parity mismatch"));
    }

    let de_user = create_participant(
        &client,
        &stack.base_url,
        &stack.service_role_key,
        &stack.project,
        "de",
    )
    .await?;
    let en_user = create_participant(
        &client,
        &stack.base_url,
        &stack.service_role_key,
        &stack.project,
        "en",
    )
    .await?;
    for (lang, (_, _, uid)) in [("de", &de_user), ("en", &en_user)] {
        let locale_sql = Query::update()
            .table(("public", "profiles"))
            .value("locale", lang)
            .and_where(Expr::col("id").eq(Expr::val(uid.as_str()).cast_as("uuid")))
            .to_string(PostgresQueryBuilder);
        run_psql(&stack.project, &locale_sql).await?;
    }
    // Prepare both themes for each user in Playwright loop via an initial update,
    // or pass DB preference SQL? Playwright script switches themes via localStorage;
    // keep DB synced for each case by pre-seeding or running per-theme!
    // Notice in original script: it updated theme in SQL per (lang, theme) iteration.
    // Let's pass `de` and `en` users with `light` and `dark` by running the matrix!
    for theme in ["light", "dark"] {
        for (_lang, (_u_email, _u_pw, uid)) in [("de", &de_user), ("en", &en_user)] {
            let pref_q = ui_preference_upsert_sql(uid, theme)?;
            run_psql(&stack.project, &pref_q).await?;
        }
    }
    let matrix_payload = serde_json::to_vec(&json!({
        "site": stack.origin,
        "backend": stack.base_url,
        "outDir": out_dir,
        "name": brand_name,
        "openApiSchema": own_schema,
        "browserUsers": {
            "de": { "email": de_user.0, "password": de_user.1 },
            "en": { "email": en_user.0, "password": en_user.1 },
        },
        "own": OWN_PATH,
        "audit": AUDIT_PATH,
    }))
    .map_err(|_| CliError::new("matrix JSON failed"))?;
    let (pw_status, _, pw_err) = run_clean_cmd(
        Path::new("node"),
        &["--input-type=module", "-e", SWAGGER_BROWSER_MATRIX_SCRIPT],
        Some(&root),
        &[("PATH", &path_env)],
        Some(&matrix_payload),
        180_000,
    )
    .await?;
    if pw_status != 0 {
        return Err(CliError::new(format!(
            "Swagger Playwright matrix failed: {}",
            String::from_utf8_lossy(&pw_err)
        )));
    }

    let expiring = checked_json(sign_in(&email).await?, 200, "Issue short-lived token").await?;
    let exp_tok = expiring["access_token"]
        .as_str()
        .ok_or_else(|| CliError::new("Missing expiring access_token"))?
        .to_owned();
    let exp = jwt_exp(&exp_tok)?;
    let now_s = Timestamp::now().as_second();
    if exp - now_s > 35 {
        return Err(CliError::new("Isolated token TTL too long"));
    }
    checked_json(
        req(
            &client,
            &stack,
            reqwest::Method::GET,
            OWN_ALIAS_PATH,
            Some(&exp_tok),
            None,
        )
        .await?,
        200,
        "Access before expiry",
    )
    .await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(70);
    loop {
        let after = req(
            &client,
            &stack,
            reqwest::Method::GET,
            OWN_ALIAS_PATH,
            Some(&exp_tok),
            None,
        )
        .await?;
        let st = after.status().as_u16();
        if st == 401 {
            if Timestamp::now().as_second() < exp {
                return Err(CliError::new("Token rejected before exp"));
            }
            break;
        }
        if st != 200 || tokio::time::Instant::now() >= deadline {
            return Err(CliError::new("Expired access must be denied"));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    let fresh = checked_json(sign_in(&email).await?, 200, "Issue fresh native token").await?;
    let current_tok = fresh["access_token"]
        .as_str()
        .ok_or_else(|| CliError::new("Missing fresh access_token"))?
        .to_owned();
    checked_json(
        req(
            &client,
            &stack,
            reqwest::Method::GET,
            OWN_ALIAS_PATH,
            Some(&current_tok),
            None,
        )
        .await?,
        200,
        "Fresh token remains valid",
    )
    .await?;

    let caller_audit = || {
        let client = client.clone();
        let stack = stack.clone();
        let body = json!({});
        let tok = current_tok.clone();
        async move {
            req(
                &client,
                &stack,
                reqwest::Method::POST,
                AUDIT_PATH,
                Some(&tok),
                Some(&body),
            )
            .await
        }
    };
    if caller_audit().await?.status().as_u16() != 403 {
        return Err(CliError::new("Participant cannot read audit"));
    }
    let grant_sql = Query::insert()
        .into_table(("public", "user_roles"))
        .columns(["user_id", "role"])
        .values([
            Expr::val(participant.as_str()).cast_as("uuid"),
            "admin".into(),
        ])
        .map_err(|_| CliError::new("sql_build_failed"))?
        .to_string(PostgresQueryBuilder);
    run_psql(&stack.project, &grant_sql).await?;
    if caller_audit().await?.status().as_u16() != 200 {
        return Err(CliError::new("Current role grants authority on same token"));
    }
    let revoke_sql = Query::delete()
        .from_table(("public", "user_roles"))
        .and_where(Expr::col("user_id").eq(Expr::val(participant.as_str()).cast_as("uuid")))
        .and_where(Expr::col("role").eq("admin"))
        .to_string(PostgresQueryBuilder);
    run_psql(&stack.project, &revoke_sql).await?;
    if caller_audit().await?.status().as_u16() != 403 {
        return Err(CliError::new("Revocation applies to same token"));
    }
    let suspend_sql = Query::update()
        .table(("public", "profiles"))
        .value("active", false)
        .and_where(Expr::col("id").eq(Expr::val(participant.as_str()).cast_as("uuid")))
        .to_string(PostgresQueryBuilder);
    run_psql(&stack.project, &suspend_sql).await?;
    if req(
        &client,
        &stack,
        reqwest::Method::GET,
        OWN_ALIAS_PATH,
        Some(&current_tok),
        None,
    )
    .await?
    .status()
    .as_u16()
        != 403
    {
        return Err(CliError::new("Suspension denies existing session"));
    }

    Ok(json!({
        "edition": edition,
        "openapi": openapi["info"]["version"],
        "browser_cases": 8,
        "checks": [
            "sign_in_email_reject_alias",
            "native_alias_parity",
            "swagger_allow_and_deny",
            "theme_locale_keyboard",
            "branded_manifest",
            "native_token_expiry",
            "current_role_grant_and_revocation",
            "suspension_of_existing_session",
        ],
    }))
}

pub async fn run_swagger_http_check_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --academy-swagger-http-check EDITION");
        return ExitCode::SUCCESS;
    }
    let [edition] = args else {
        eprintln!("Usage: luminovia-ops --academy-swagger-http-check EDITION");
        return ExitCode::FAILURE;
    };
    let Ok(cwd) = std::env::current_dir() else {
        eprintln!("cwd unavailable");
        return ExitCode::FAILURE;
    };
    match run_swagger_http_check(&cwd, edition).await {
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

fn ui_preference_upsert_sql(uid: &str, theme: &str) -> Result<String, CliError> {
    Ok(Query::insert()
        .into_table(("private", "account_ui_preferences"))
        .columns(["user_id", "theme", "version"])
        .values([Expr::val(uid).cast_as("uuid"), theme.into(), 1.into()])
        .map_err(|_| CliError::new("sql_build_failed"))?
        .on_conflict(
            sea_query::OnConflict::column("user_id")
                .update_column("theme")
                .value(
                    "version",
                    Expr::col(("private", "account_ui_preferences", "version")).add(1),
                )
                .to_owned(),
        )
        .to_string(PostgresQueryBuilder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_preference_upsert_sql_matches_expected_conflict_clause() {
        let sql = ui_preference_upsert_sql("00000000-0000-4000-8000-000000000001", "dark")
            .expect("sql should build");
        assert!(
            sql.contains(
                r#"ON CONFLICT ("user_id") DO UPDATE SET "theme" = "excluded"."theme", "version" = "private"."account_ui_preferences"."version" + 1"#
            ),
            "unexpected SQL: {sql}"
        );
    }
}
