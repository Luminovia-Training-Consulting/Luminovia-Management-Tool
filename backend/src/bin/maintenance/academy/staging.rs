use serde_json::{Value, json};

fn path_inside(a: &str, b: &str) -> bool {
    a == b || a.strip_prefix(b).is_some_and(|tail| tail.starts_with('/'))
}
fn url(value: &str, root: bool) -> Option<(String, String)> {
    if !value.starts_with("https://")
        || value
            .bytes()
            .any(|b| !(b.is_ascii_alphanumeric() || b"._:/-".contains(&b)))
    {
        return None;
    }
    let parsed = reqwest::Url::parse(value).ok()?;
    let host = parsed.domain()?;
    let path = parsed.path();
    if host == "cms.luminovia.org"
        || host.len() > 253
        || !host.contains('.')
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        || (root && path != "/")
        || path.contains("//")
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_-".contains(&b))
        || (parsed.as_str() != value && parsed.as_str() != format!("{value}/"))
    {
        return None;
    }
    Some((
        parsed.as_str().trim_end_matches('/').to_owned(),
        path.to_owned(),
    ))
}

pub(super) fn plan(input: &Value) -> Result<Value, &'static str> {
    let c = &input["config"];
    let invalid = "academy_staging_https_url";
    let (site, _) = url(c["portal_origin"].as_str().ok_or(invalid)?, true).ok_or(invalid)?;
    let (api, api_path) = url(c["api_base_url"].as_str().ok_or(invalid)?, false).ok_or(invalid)?;
    if url(input["public_url"].as_str().ok_or(invalid)?, false)
        .ok_or(invalid)?
        .0
        != api
    {
        return Err("academy_staging_public_url_mismatch");
    }
    let smtp = &c["smtp"];
    if smtp["mode"] == "provider" && (smtp["port"] == 465) != (smtp["security"] == "implicit_tls") {
        return Err("academy_staging_smtp_policy");
    }
    let infra =
        environment(c, smtp, site, api, api_path).ok_or("academy_staging_target_collision")?;
    match input.get("verified") {
        None => Ok(infra),
        Some(facts) => release(c, facts, infra),
    }
}

fn environment(
    c: &Value,
    smtp: &Value,
    site: String,
    api: String,
    api_path: String,
) -> Option<Value> {
    let project = c.get("compose_project")?.as_str()?;
    let network = c.get("backend_network")?.as_str()?;
    let data = c.get("data_directory")?.as_str()?;
    let backup = c.get("backup_directory")?.as_str()?;
    let reserved = ["/opt/luminovia-portal", "/var/backups/luminovia-complete"];
    if site == api
        || [project, network].iter().any(|n| {
            [
                "luminovia-supabase",
                "luminovia-portal",
                "luminovia-portal-backend",
            ]
            .contains(n)
        })
        || path_inside(backup, data)
        || path_inside(data, backup)
        || [data, backup].iter().any(|p| {
            reserved
                .iter()
                .any(|r| path_inside(p, r) || path_inside(r, p))
        })
    {
        return None;
    }
    let id = c.get("installation_id")?.as_str()?.replace('-', "");
    let verify = format!("{}/auth/v1/verify", api_path.trim_end_matches('/'));
    let redirects = json!([
        format!("{site}/auth/callback"),
        format!("{site}/auth/password")
    ]);
    let env = json!({"PORTAL_APP_ORIGIN":site,"PORTAL_ALLOWED_ORIGINS":site,"PORTAL_MAIL_TEMPLATE_ORIGIN":site,
      "PORTAL_BACKEND_NETWORK":network,"PORTAL_DATA_DIR":data,"PORTAL_INVITES_ENABLED":"false","PORTAL_WEBSITE_ENQUIRIES_ENABLED":"false",
      "SUPABASE_PUBLIC_URL":api,"API_EXTERNAL_URL":format!("{api}/auth/v1"),"SITE_URL":site,"ADDITIONAL_REDIRECT_URLS":format!("{site}/auth/callback,{site}/auth/password"),
      "MAILER_URLPATHS_INVITE":verify,"MAILER_URLPATHS_CONFIRMATION":verify,"MAILER_URLPATHS_RECOVERY":verify,"MAILER_URLPATHS_EMAIL_CHANGE":verify,
      "SMTP_ADMIN_EMAIL":smtp.get("sender_email")?,"SMTP_SENDER_NAME":smtp.get("sender_name")?,"GLOBAL_S3_BUCKET":format!("academy-{id}-files"),"STORAGE_TENANT_ID":format!("academy-{id}"),"REGION":c.get("data_region")?});
    Some(json!({"site":site,"api":api,"redirects":redirects,"verifyPath":verify,"environment":env}))
}

// The operator checks signatures and browser bytes locally. Only public
// metadata reaches this planner. An inactive renewal can finish an already
// committed exchange, never grant a new licence.
fn release(c: &Value, facts: &Value, infra: Value) -> Result<Value, &'static str> {
    match facts["licence_state"].as_str() {
        Some("active") => (),
        Some("grace" | "expired") if facts["renewal"] == true => (),
        _ => return Err("academy_staging_inactive_licence"),
    }
    if facts["backend"] != infra["api"] {
        return Err("academy_staging_signed_backend_mismatch");
    }
    let invalid = "academy_plan_invalid";
    if facts["installation_id"] != c["installation_id"]
        || facts["edition"] != c["edition"]
        || facts["source_revision"] != c["release_commit"]
        || !facts["limits"].is_object()
    {
        return Err(invalid);
    }
    let select = |source: &Value, keys: &[&str]| -> Result<Value, &'static str> {
        let mut output = json!({});
        for key in keys {
            output[*key] = source
                .get(*key)
                .filter(|v| !v.is_null())
                .ok_or(invalid)?
                .clone();
        }
        Ok(output)
    };
    let release = select(
        facts,
        &[
            "installation_id",
            "edition",
            "source_revision",
            "package_lock_sha256",
            "archive_sha256",
            "licence_state",
            "browser_public_key_sha256",
        ],
    )?;
    let infrastructure = select(
        c,
        &[
            "compose_project",
            "backend_network",
            "data_directory",
            "backup_directory",
            "backup_retention_days",
            "data_region",
            "time_zone",
            "tls",
            "smtp",
        ],
    )?;
    let site = infra["site"].as_str().ok_or(invalid)?;
    let standard = facts["first_module"].as_str().ok_or(invalid)? == "lms-standard";
    let plan = json!({
        "version":1,"kind":"academy-staging-plan","state":"offline-preflight-verified","customer_ready":false,
        "release":release,"licensed_limits":facts["limits"],"infrastructure":infrastructure,
        "browser":{"origin":site,"api_base_url":infra["api"],"name":facts["name"],"language":facts["language"]},
        "auth":{"allowed_origins":[site],"redirect_urls":infra["redirects"],"mail_verify_path":infra["verifyPath"],
        "mail_template_urls":[format!("{site}/mail-templates/invite.html"),format!("{site}/mail-templates/recovery.html")]},
        "environment":infra["environment"],
        "pending":[
          "isolated runtime and persistent volume setup",
          "gateway public key, DNS, TLS and Auth callback checks",
          "branded Auth templates and SMTP acceptance",
          "reviewed migrations, licensed database and first administrator",
          "Storage, file validation, realtime, quota and health acceptance",
          "independent encrypted backup, restore and retained-data upgrade"
        ]
    });
    Ok(json!({"plan":plan,"standard":standard}))
}
