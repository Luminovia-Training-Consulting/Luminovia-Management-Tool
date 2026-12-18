//! Port of `scripts/academy-course-material-rehearsal.mjs`.

use super::rehearsal_env::{
    assert_local_docker, build_local_config, clean_env, copy_filtered_dir, ensure_loopback_network,
    remove_loopback_network, run_env_cmd, verify_loopback_bindings,
};
use super::rehearsal_http::run_course_material_http_check;
use super::rehearsal_stack::{LocalStackInfo, build_http_client, load_local_stack, rand_uuid};
use super::rehearsal_swagger::run_swagger_http_check;
use super::{CliError, is_valid_edition, repo_root, set_mode};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use luminovia_backend::hex::random_hex;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, LOCATION, ORIGIN};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Duration;
use tokio::process::Command;

fn read_mailpit_port(cwd: &Path) -> Result<u16, CliError> {
    let config = fs::read_to_string(cwd.join("supabase/config.toml"))
        .map_err(|_| CliError::new("Failed to read supabase/config.toml"))?;
    let mut section = String::new();
    let mut local_smtp_enabled = false;
    let mut local_smtp_port: Option<u16> = None;
    for raw in config.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_owned();
            if section == "auth.email.smtp" {
                return Err(CliError::new("External mail is forbidden in capture mode."));
            }
            continue;
        }
        if section == "local_smtp"
            && let Some((k, v)) = line.split_once('=')
        {
            match k.trim() {
                "enabled" => local_smtp_enabled = v.trim() == "true",
                "port" => local_smtp_port = v.trim().parse::<u16>().ok(),
                _ => {}
            }
        }
    }
    if !local_smtp_enabled {
        return Err(CliError::new(
            "An owned loopback Auth and Mailpit are required.",
        ));
    }
    local_smtp_port.ok_or_else(|| CliError::new("An owned loopback Auth and Mailpit are required."))
}

fn is_fictional_admin_email(email: &str) -> bool {
    let Some(rest) = email.strip_prefix("fictional-administrator-") else {
        return false;
    };
    let Some(mid) = rest.strip_suffix("@example.invalid") else {
        return false;
    };
    !mid.is_empty()
        && mid
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f' | b'-'))
}

fn query_param(url: &url::Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.is_empty())
}

fn extract_auth_mail_link(
    html: &str,
    expected_origin: &str,
    expected_path: &str,
    expected_type: &str,
    token_param: &str,
) -> Result<url::Url, CliError> {
    let mut matches = Vec::new();
    let mut rest = html;
    while let Some(idx) = rest.find("href=\"") {
        let after = &rest[idx + 6..];
        let Some(end) = after.find('"') else {
            break;
        };
        let raw_href = after[..end].replace("&amp;", "&");
        rest = &after[end + 1..];
        let Ok(parsed) = url::Url::parse(&raw_href) else {
            continue;
        };
        if parsed.origin().ascii_serialization() != expected_origin
            || parsed.path() != expected_path
            || !parsed.username().is_empty()
            || parsed.password().is_some()
        {
            continue;
        }
        let type_vals: Vec<_> = parsed
            .query_pairs()
            .filter(|(k, _)| k == "type")
            .map(|(_, v)| v.into_owned())
            .collect();
        let token_vals: Vec<_> = parsed
            .query_pairs()
            .filter(|(k, _)| k == token_param)
            .map(|(_, v)| v.into_owned())
            .collect();
        if type_vals.len() == 1
            && type_vals[0] == expected_type
            && token_vals.len() == 1
            && !token_vals[0].is_empty()
        {
            matches.push(parsed);
        }
    }
    if matches.len() != 1 {
        return Err(CliError::new(
            "Expected exactly one local Auth action link.",
        ));
    }
    Ok(matches.remove(0))
}

async fn get_mailbox_json(
    client: &reqwest::Client,
    mailbox: &str,
    path: &str,
) -> Result<Value, CliError> {
    let resp = client
        .get(format!("{mailbox}{path}"))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| CliError::new(format!("Mailpit request failed: {e}")))?;
    if resp.status().as_u16() != 200 {
        return Err(CliError::new("Local Mailpit must be available."));
    }
    resp.json()
        .await
        .map_err(|_| CliError::new("Invalid Mailpit JSON"))
}

struct MailLinkExpectation<'a> {
    origin: &'a str,
    path: &'a str,
    link_type: &'a str,
    token_param: &'a str,
}

async fn poll_mailpit_link(
    client: &reqwest::Client,
    mailbox: &str,
    email: &str,
    previous_id: Option<&str>,
    expectation: MailLinkExpectation<'_>,
) -> Result<(String, url::Url), CliError> {
    for _ in 0..50 {
        let inbox = get_mailbox_json(client, mailbox, "/api/v1/messages").await?;
        let messages = inbox["messages"]
            .as_array()
            .ok_or_else(|| CliError::new("Invalid Mailpit messages list"))?;
        let matches: Vec<&str> = messages
            .iter()
            .filter_map(|msg| {
                let id = msg["ID"].as_str()?;
                if previous_id == Some(id) {
                    return None;
                }
                let matched_to = msg["To"].as_array().is_some_and(|to| {
                    to.iter()
                        .any(|addr| addr["Address"].as_str() == Some(email))
                });
                matched_to.then_some(id)
            })
            .collect();
        if !matches.is_empty() {
            if matches.len() != 1 {
                return Err(CliError::new("Exactly one new message per operation."));
            }
            let id = matches[0].to_owned();
            let message =
                get_mailbox_json(client, mailbox, &format!("/api/v1/message/{id}")).await?;
            let html = message["HTML"]
                .as_str()
                .ok_or_else(|| CliError::new("Mailpit message missing HTML"))?;
            let subject = message["Subject"].as_str().unwrap_or("");
            if !html.contains("Lernportal / Learning portal")
                || html.contains("Luminovia")
                || subject.contains("Luminovia")
            {
                return Err(CliError::new(
                    "Captured Academy email branding validation failed.",
                ));
            }
            let href = extract_auth_mail_link(
                html,
                expectation.origin,
                expectation.path,
                expectation.link_type,
                expectation.token_param,
            )?;
            return Ok((id, href));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Err(CliError::new(
        "No fictional delivery reached the owned Mailpit inbox.",
    ))
}

async fn post_portal_json(
    client: &reqwest::Client,
    stack: &LocalStackInfo,
    url_or_path: &str,
    body: &Value,
    token: Option<&str>,
) -> Result<reqwest::Response, CliError> {
    let url = if url_or_path.starts_with("http://") || url_or_path.starts_with("https://") {
        url_or_path.to_owned()
    } else {
        format!("{}{url_or_path}", stack.base_url)
    };
    let mut req = client
        .post(url)
        .header(ORIGIN, &stack.origin)
        .header("apikey", &stack.anon_key)
        .header(CONTENT_TYPE, "application/json")
        .json(body);
    if let Some(bearer) = token {
        req = req.header(AUTHORIZATION, format!("Bearer {bearer}"));
    }
    req.send()
        .await
        .map_err(|e| CliError::new(format!("HTTP POST failed ({url_or_path}): {e}")))
}

async fn run_auth_delivery_check(cwd: &Path) -> Result<Value, CliError> {
    let stack = load_local_stack(cwd).await?;
    let capture_port = read_mailpit_port(cwd)?;
    let mailbox = format!("http://127.0.0.1:{capture_port}");
    let client = build_http_client(15)?;

    let users_resp = client
        .get(format!("{}/auth/v1/admin/users", stack.base_url))
        .header("apikey", &stack.service_role_key)
        .header(AUTHORIZATION, format!("Bearer {}", stack.service_role_key))
        .send()
        .await
        .map_err(|e| CliError::new(format!("List owned fixture users failed: {e}")))?;
    if !users_resp.status().is_success() {
        return Err(CliError::new("List owned fixture users."));
    }
    let users_body: Value = users_resp
        .json()
        .await
        .map_err(|_| CliError::new("Invalid admin users JSON"))?;
    let admins: Vec<(&str, &str)> = users_body["users"]
        .as_array()
        .ok_or_else(|| CliError::new("Missing users array"))?
        .iter()
        .filter_map(|u| {
            let id = u["id"].as_str()?;
            let email = u["email"].as_str()?;
            is_fictional_admin_email(email).then_some((id, email))
        })
        .collect();
    if admins.len() != 1 {
        return Err(CliError::new(
            "The material rehearsal creates one local administrator.",
        ));
    }
    let (admin_id, admin_email) = admins[0];

    let admin_password = format!("A1!a-{}", rand_uuid()?);
    let update_admin = client
        .put(format!("{}/auth/v1/admin/users/{admin_id}", stack.base_url))
        .header("apikey", &stack.service_role_key)
        .header(AUTHORIZATION, format!("Bearer {}", stack.service_role_key))
        .json(&json!({ "password": admin_password }))
        .send()
        .await
        .map_err(|e| CliError::new(format!("Update admin password failed: {e}")))?;
    if !update_admin.status().is_success() {
        return Err(CliError::new("Set the disposable administrator password."));
    }

    let admin_sign_in = client
        .post(format!(
            "{}/auth/v1/token?grant_type=password",
            stack.base_url
        ))
        .header("apikey", &stack.anon_key)
        .json(&json!({ "email": admin_email, "password": admin_password }))
        .send()
        .await
        .map_err(|e| CliError::new(format!("Admin sign-in failed: {e}")))?;
    if !admin_sign_in.status().is_success() {
        return Err(CliError::new(
            "Sign in with the real administrator account.",
        ));
    }
    let admin_session: Value = admin_sign_in
        .json()
        .await
        .map_err(|_| CliError::new("Invalid admin session JSON"))?;
    let admin_token = admin_session["access_token"]
        .as_str()
        .ok_or_else(|| CliError::new("Missing admin access_token"))?;

    let email = format!("academy-delivery-{}@example.invalid", rand_uuid()?);
    let invitation = json!({
        "mode": "invite",
        "role": "lecturer",
        "organisation_id": null,
        "display_name": "Fictional Academy lecturer",
        "email": email,
        "idempotency_key": rand_uuid()?,
    });
    let sent = post_portal_json(
        &client,
        &stack,
        "/functions/v1/accounts/v1/academy/users",
        &invitation,
        Some(admin_token),
    )
    .await?;
    if sent.status().as_u16() != 201 {
        return Err(CliError::new(
            "The Academy accounts facade created the native invitation.",
        ));
    }
    let account: Value = sent
        .json()
        .await
        .map_err(|_| CliError::new("Invalid invitation response JSON"))?;
    if account["status"].as_str() != Some("created") {
        return Err(CliError::new("Expected created invitation status."));
    }
    let account_user_id = account["user_id"]
        .as_str()
        .ok_or_else(|| CliError::new("Invitation response missing user_id"))?
        .to_owned();

    let retry = post_portal_json(
        &client,
        &stack,
        "/functions/v1/accounts/v1/academy/users",
        &invitation,
        Some(admin_token),
    )
    .await?;
    if retry.status().as_u16() != 200 {
        return Err(CliError::new(
            "The same invitation must be recognised on retry.",
        ));
    }
    let retry_body: Value = retry
        .json()
        .await
        .map_err(|_| CliError::new("Invalid invitation retry JSON"))?;
    if retry_body != account {
        return Err(CliError::new("Invitation retry body mismatch."));
    }

    let (invite_msg_id, invite_href) = poll_mailpit_link(
        &client,
        &mailbox,
        &email,
        None,
        MailLinkExpectation {
            origin: &stack.origin,
            path: "/auth/callback",
            link_type: "invite",
            token_param: "token_hash",
        },
    )
    .await?;
    let invite_token = query_param(&invite_href, "token_hash")
        .ok_or_else(|| CliError::new("The invitation provides a one-time token hash."))?;

    let verify_resp = client
        .post(format!("{}/auth/v1/verify", stack.base_url))
        .header("apikey", &stack.anon_key)
        .json(&json!({ "type": "invite", "token_hash": invite_token }))
        .send()
        .await
        .map_err(|e| CliError::new(format!("verifyOtp failed: {e}")))?;
    if !verify_resp.status().is_success() {
        return Err(CliError::new(
            "Accept the captured invitation through native Auth.",
        ));
    }
    let accepted: Value = verify_resp
        .json()
        .await
        .map_err(|_| CliError::new("Invalid verifyOtp JSON"))?;
    if accepted["user"]["id"].as_str() != Some(account_user_id.as_str()) {
        return Err(CliError::new("Verified invite user id mismatch."));
    }
    let lecturer_token = accepted["access_token"]
        .as_str()
        .ok_or_else(|| CliError::new("Missing lecturer access_token"))?;

    let selected_password = format!("B2!b-{}", rand_uuid()?);
    let set_pw = client
        .put(format!("{}/auth/v1/user", stack.base_url))
        .header("apikey", &stack.anon_key)
        .header(AUTHORIZATION, format!("Bearer {lecturer_token}"))
        .json(&json!({ "password": selected_password }))
        .send()
        .await
        .map_err(|e| CliError::new(format!("updateUser failed: {e}")))?;
    if !set_pw.status().is_success() {
        return Err(CliError::new("Set the lecturer's first password."));
    }

    for identifier in [email.clone(), email.to_uppercase()] {
        let resp = post_portal_json(
            &client,
            &stack,
            "/functions/v1/human-login",
            &json!({ "identifier": identifier, "password": selected_password }),
            None,
        )
        .await?;
        if resp.status().as_u16() != 200 {
            return Err(CliError::new("Human login with email failed."));
        }
        let session: Value = resp
            .json()
            .await
            .map_err(|_| CliError::new("Invalid human-login JSON"))?;
        let access_token = session["access_token"]
            .as_str()
            .ok_or_else(|| CliError::new("Missing session access_token"))?;
        let actor_resp = client
            .get(format!("{}/auth/v1/user", stack.base_url))
            .header("apikey", &stack.anon_key)
            .header(AUTHORIZATION, format!("Bearer {access_token}"))
            .send()
            .await
            .map_err(|e| CliError::new(format!("getUser failed: {e}")))?;
        if !actor_resp.status().is_success() {
            return Err(CliError::new("Resolve the issued account session."));
        }
        let actor: Value = actor_resp
            .json()
            .await
            .map_err(|_| CliError::new("Invalid getUser JSON"))?;
        if actor["id"].as_str() != Some(account_user_id.as_str()) {
            return Err(CliError::new("Resolved account user id mismatch."));
        }
    }

    let alias = format!("fixture-{}", &rand_uuid()?[..12]);
    let alias_resp = post_portal_json(
        &client,
        &stack,
        "/functions/v1/human-login",
        &json!({ "identifier": alias, "password": selected_password }),
        None,
    )
    .await?;
    if alias_resp.status().as_u16() != 401 {
        return Err(CliError::new("Username alias login must be rejected."));
    }

    let mut verifier_bytes = [0u8; 42];
    getrandom::fill(&mut verifier_bytes).map_err(|_| CliError::new("csprng_failed"))?;
    let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut recover_url = url::Url::parse(&format!("{}/auth/v1/recover", stack.base_url))
        .map_err(|_| CliError::new("Invalid recover URL"))?;
    recover_url
        .query_pairs_mut()
        .append_pair("redirect_to", &format!("{}/auth/callback", stack.origin));
    let requested = post_portal_json(
        &client,
        &stack,
        recover_url.as_str(),
        &json!({
            "email": email,
            "code_challenge": challenge,
            "code_challenge_method": "s256",
        }),
        None,
    )
    .await?;
    if requested.status().as_u16() != 200 {
        return Err(CliError::new("Request native email recovery."));
    }

    let (_, recovery_href) = poll_mailpit_link(
        &client,
        &mailbox,
        &email,
        Some(&invite_msg_id),
        MailLinkExpectation {
            origin: &stack.base_url,
            path: "/auth/v1/verify",
            link_type: "recovery",
            token_param: "token",
        },
    )
    .await?;
    let confirmation = client
        .get(recovery_href)
        .send()
        .await
        .map_err(|e| CliError::new(format!("Recovery verify GET failed: {e}")))?;
    if !matches!(confirmation.status().as_u16(), 302 | 303) {
        return Err(CliError::new("Native Auth redirects after verification."));
    }
    let location = confirmation
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| CliError::new("Recovery redirect missing location header"))?;
    let callback = url::Url::parse(location)
        .map_err(|_| CliError::new("Invalid recovery redirect location"))?;
    if callback.origin().ascii_serialization() != stack.origin
        || callback.path() != "/auth/callback"
    {
        return Err(CliError::new("Recovery callback origin or path mismatch."));
    }
    let code = query_param(&callback, "code")
        .ok_or_else(|| CliError::new("Recovery provides a one-use PKCE code."))?;

    let pkce_body = json!({ "auth_code": code, "code_verifier": verifier });
    let exchanged = post_portal_json(
        &client,
        &stack,
        "/auth/v1/token?grant_type=pkce",
        &pkce_body,
        None,
    )
    .await?;
    if exchanged.status().as_u16() != 200 {
        return Err(CliError::new("PKCE token exchange failed."));
    }
    let session: Value = exchanged
        .json()
        .await
        .map_err(|_| CliError::new("Invalid PKCE session JSON"))?;
    if session["user"]["id"].as_str() != Some(account_user_id.as_str()) {
        return Err(CliError::new("PKCE session user id mismatch."));
    }
    let recovery_token = session["access_token"]
        .as_str()
        .ok_or_else(|| CliError::new("PKCE session missing access_token"))?;

    let duplicate = post_portal_json(
        &client,
        &stack,
        "/auth/v1/token?grant_type=pkce",
        &pkce_body,
        None,
    )
    .await?;
    if !(400..500).contains(&duplicate.status().as_u16()) {
        return Err(CliError::new("PKCE replay must be denied."));
    }

    let replacement_password = format!("C3!c-{}", rand_uuid()?);
    let recovered_pw = client
        .put(format!("{}/auth/v1/user", stack.base_url))
        .header("apikey", &stack.anon_key)
        .header(AUTHORIZATION, format!("Bearer {recovery_token}"))
        .json(&json!({ "password": replacement_password }))
        .send()
        .await
        .map_err(|e| CliError::new(format!("Replacement password update failed: {e}")))?;
    if !recovered_pw.status().is_success() {
        return Err(CliError::new(
            "Complete recovery by setting the replacement password.",
        ));
    }

    let old = post_portal_json(
        &client,
        &stack,
        "/functions/v1/human-login",
        &json!({ "identifier": email, "password": selected_password }),
        None,
    )
    .await?;
    if old.status().as_u16() != 401 {
        return Err(CliError::new("The old password is rejected."));
    }
    let next = post_portal_json(
        &client,
        &stack,
        "/functions/v1/human-login",
        &json!({ "identifier": email, "password": replacement_password }),
        None,
    )
    .await?;
    if next.status().as_u16() != 200 {
        return Err(CliError::new("The replacement password signs in."));
    }

    Ok(json!({
        "evidence": "isolated-local-mailpit",
        "checks": [
            "academy_invitation",
            "idempotent_delivery",
            "invite_callback",
            "first_password",
            "email_login_and_username_rejection",
            "email_recovery",
            "recovery_callback",
            "one_time_pkce",
            "recovered_password",
        ],
    }))
}

async fn wait_for_files(base: &str, origin: &str) -> Result<(), CliError> {
    let client = build_http_client(2)?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while tokio::time::Instant::now() < deadline {
        if let Ok(resp) = client
            .request(
                reqwest::Method::OPTIONS,
                format!("{base}/functions/v1/files"),
            )
            .header("Origin", origin)
            .send()
            .await
            && resp.status().as_u16() == 204
        {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    Err(CliError::new(
        "Isolated Academy file gateway did not return HTTP 204.",
    ))
}

async fn stage_migrations(
    root: &Path,
    dst: &Path,
    env: &[(String, String)],
) -> Result<(), CliError> {
    let crate_dir = root.join("scripts/revamp/migration-history");
    let target_dir = crate_dir.join("target");
    let bin = target_dir.join(if cfg!(windows) {
        "debug/migration-history.exe"
    } else {
        "debug/migration-history"
    });
    if !bin.exists() {
        run_env_cmd(
            Path::new("cargo"),
            &[
                "build",
                "--locked",
                "--offline",
                "--quiet",
                "--bin",
                "migration-history",
                "--manifest-path",
                &crate_dir.join("Cargo.toml").to_string_lossy(),
                "--target-dir",
                &target_dir.to_string_lossy(),
            ],
            root,
            env,
            300_000,
        )
        .await?;
    }
    run_env_cmd(
        &bin,
        &[
            "stage-migrations",
            &root.to_string_lossy(),
            &dst.to_string_lossy(),
        ],
        root,
        &[],
        120_000,
    )
    .await?;
    Ok(())
}

fn link_node_modules(src: &Path, dst: &Path) -> Result<(), CliError> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src, dst)
            .map_err(|_| CliError::new("Failed to symlink node_modules"))
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(src, dst)
            .map_err(|_| CliError::new("Failed to symlink node_modules"))
    }
}

pub async fn run_course_material_rehearsal_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-course-material-rehearsal [--swagger] [--auth-mail] [customer-self-hosted|customer-managed]"
        );
        return ExitCode::SUCCESS;
    }
    match rehearsal_impl(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn rehearsal_impl(args: &[String]) -> Result<(), CliError> {
    let check_swagger = args.iter().any(|a| a == "--swagger");
    let check_auth_mail = args.iter().any(|a| a == "--auth-mail");
    let requested: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|&a| a != "--swagger" && a != "--auth-mail")
        .collect();
    if requested.len() > 1 || !requested.iter().all(|e| is_valid_edition(e)) {
        return Err(CliError::new(
            "Usage: luminovia-ops --academy-course-material-rehearsal [--swagger] [--auth-mail] [customer-self-hosted|customer-managed]",
        ));
    }
    let editions: Vec<&str> = if requested.is_empty() {
        vec!["customer-self-hosted", "customer-managed"]
    } else {
        requested
    };
    let root = repo_root()?;
    let docker_host = assert_local_docker().await?;
    let env = clean_env(&docker_host);
    let release = run_env_cmd(
        Path::new("git"),
        &["rev-parse", "HEAD"],
        &root,
        &env,
        15_000,
    )
    .await?
    .trim()
    .to_owned();
    let working_tree_modified = !run_env_cmd(
        Path::new("git"),
        &["status", "--porcelain"],
        &root,
        &env,
        15_000,
    )
    .await?
    .trim()
    .is_empty();

    for edition in editions {
        let project = format!(
            "luminovia-portal-test-{}",
            random_hex(4).map_err(|_| CliError::new("random_hex failed"))?
        );
        let directory: PathBuf = std::env::temp_dir().join(format!(
            "luminovia-academy-material-{}",
            random_hex(6).map_err(|_| CliError::new("random_hex failed"))?
        ));
        fs::create_dir_all(&directory).map_err(|_| CliError::new("mkdtemp failed"))?;
        let cli = directory.join(if cfg!(windows) {
            "node_modules/.bin/supabase.exe"
        } else {
            "node_modules/.bin/supabase"
        });
        let mut edge_child: Option<tokio::process::Child> = None;
        let mut network_ready = false;
        let mut stack_attempted = false;

        let attempt: Result<(), CliError> = async {
            let (config, origin, base) =
                build_local_config(&root, &project, check_swagger, check_auth_mail)?;
            fs::create_dir_all(directory.join("supabase"))
                .map_err(|_| CliError::new("mkdir supabase failed"))?;
            stage_migrations(&root, &directory.join("supabase/migrations"), &env).await?;
            for component in ["functions", "templates"] {
                copy_filtered_dir(
                    &root.join("supabase").join(component),
                    &directory.join("supabase").join(component),
                    &root,
                )?;
            }
            link_node_modules(&root.join("node_modules"), &directory.join("node_modules"))?;
            let cfg_path = directory.join("supabase/config.toml");
            fs::write(&cfg_path, config).map_err(|_| CliError::new("write config.toml failed"))?;
            set_mode(&cfg_path, 0o600)?;

            let network = ensure_loopback_network(&project, &directory, &env).await?;
            network_ready = true;
            println!("Starting isolated Academy rehearsal for {edition}.");
            stack_attempted = true;
            run_env_cmd(
                &cli,
                &[
                    "start",
                    "--network-id",
                    &network,
                    "--exclude",
                    "studio,postgres-meta,edge-runtime,logflare,vector,imgproxy,supavisor",
                ],
                &directory,
                &env,
                240_000,
            )
            .await?;
            verify_loopback_bindings(&project, false, &directory, &env).await?;

            let edge_env = directory.join("edge.env");
            let edge_env_body = format!(
                "PORTAL_ALLOWED_ORIGINS={origin}\nPORTAL_APP_ORIGIN={origin}\n{}",
                if check_auth_mail {
                    "PORTAL_INVITES_ENABLED=true\n"
                } else {
                    ""
                }
            );
            fs::write(&edge_env, edge_env_body)
                .map_err(|_| CliError::new("write edge.env failed"))?;
            set_mode(&edge_env, 0o600)?;

            let mut edge_cmd = Command::new(&cli);
            edge_cmd
                .args([
                    "functions",
                    "serve",
                    "--network-id",
                    &network,
                    "--env-file",
                    &edge_env.to_string_lossy(),
                ])
                .current_dir(&directory)
                .env_clear()
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            for (k, v) in &env {
                edge_cmd.env(k, v);
            }
            edge_child = Some(
                edge_cmd
                    .spawn()
                    .map_err(|_| CliError::new("Failed to start functions serve"))?,
            );

            wait_for_files(&base, &origin).await?;
            verify_loopback_bindings(&project, true, &directory, &env).await?;

            let mut receipt = run_course_material_http_check(&directory, edition, &release).await?;
            if check_auth_mail {
                receipt["auth_mail"] = run_auth_delivery_check(&directory).await?;
            }
            if check_swagger {
                receipt["swagger"] = run_swagger_http_check(&directory, edition).await?;
            }
            receipt["evidence"] = json!("isolated-local");
            receipt["working_tree_modified"] = json!(working_tree_modified);
            println!("{receipt}");
            Ok(())
        }
        .await;

        if let Some(mut child) = edge_child {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        if stack_attempted {
            let _ = run_env_cmd(
                &cli,
                &["stop", "--project-id", &project, "--no-backup"],
                &directory,
                &env,
                120_000,
            )
            .await;
        }
        if network_ready {
            let _ = remove_loopback_network(&project, &directory, &env).await;
        }
        let _ = fs::remove_dir_all(&directory);
        attempt?;
    }
    Ok(())
}
