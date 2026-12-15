use std::collections::BTreeMap;

pub(super) fn server(
    o: &super::options::Options,
) -> Result<BTreeMap<String, String>, &'static str> {
    let mut map = super::keys::generate()?;
    let public_url = &o.api;
    let portal_origin = &o.portal;
    let verify = o.verify_path.clone();
    let mut fixed = BTreeMap::from([
        ("PORTAL_APP_ORIGIN".to_owned(), portal_origin.clone()),
        (
            "PORTAL_MAIL_TEMPLATE_ORIGIN".to_owned(),
            portal_origin.clone(),
        ),
        ("PORTAL_BACKEND_NETWORK".to_owned(), o.network.clone()),
        ("PORTAL_DATA_DIR".to_owned(), o.data.clone()),
        ("PORTAL_INVITES_ENABLED".to_owned(), "true".to_owned()),
        (
            "PORTAL_TOTP_ENABLED".to_owned(),
            o.authenticator.to_string(),
        ),
        (
            "PORTAL_TOTP_SECURITY_MAIL_ENABLED".to_owned(),
            o.security_notices.to_string(),
        ),
        (
            "PORTAL_WEBSITE_ENQUIRIES_ENABLED".to_owned(),
            "false".to_owned(),
        ),
        ("PORTAL_WEBSITE_ORIGIN".to_owned(), String::new()),
        (
            "PORTAL_WEBSITE_PRIVACY_NOTICE_VERSION".to_owned(),
            String::new(),
        ),
        ("PORTAL_WEBSITE_INTEGRATION_TOKEN".to_owned(), String::new()),
        (
            "PORTAL_FUNCTIONS_MEMORY_LIMIT".to_owned(),
            "1280m".to_owned(),
        ),
        (
            "PORTAL_MAIL_RELAY_URL".to_owned(),
            "http://mail-relay:8080".to_owned(),
        ),
        ("SUPABASE_PUBLIC_URL".to_owned(), public_url.to_owned()),
        (
            "API_EXTERNAL_URL".to_owned(),
            format!("{public_url}/auth/v1"),
        ),
        ("SITE_URL".to_owned(), portal_origin.clone()),
        (
            "ADDITIONAL_REDIRECT_URLS".to_owned(),
            format!("{portal_origin}/auth/callback,{portal_origin}/auth/password"),
        ),
        ("POSTGRES_HOST".to_owned(), "db".to_owned()),
        ("POSTGRES_PORT".to_owned(), "5432".to_owned()),
        ("POSTGRES_DB".to_owned(), "postgres".to_owned()),
        ("JWT_EXPIRY".to_owned(), "3600".to_owned()),
        ("DASHBOARD_USERNAME".to_owned(), "disabled".to_owned()),
        (
            "PGRST_DB_SCHEMAS".to_owned(),
            "public,graphql_public".to_owned(),
        ),
        ("PGRST_DB_MAX_ROWS".to_owned(), "1000".to_owned()),
        (
            "PGRST_DB_EXTRA_SEARCH_PATH".to_owned(),
            "public,extensions".to_owned(),
        ),
        (
            "SMTP_ADMIN_EMAIL".to_owned(),
            "no-reply@example.invalid".to_owned(),
        ),
        ("SMTP_HOST".to_owned(), "mail-relay".to_owned()),
        ("SMTP_PORT".to_owned(), "2525".to_owned()),
        ("SMTP_SENDER_NAME".to_owned(), "Luminovia Portal".to_owned()),
        ("MAILER_URLPATHS_INVITE".to_owned(), verify.clone()),
        ("MAILER_URLPATHS_CONFIRMATION".to_owned(), verify.clone()),
        ("MAILER_URLPATHS_RECOVERY".to_owned(), verify.clone()),
        ("MAILER_URLPATHS_EMAIL_CHANGE".to_owned(), verify),
        ("GLOBAL_S3_BUCKET".to_owned(), "portal-storage".to_owned()),
        (
            "STORAGE_TENANT_ID".to_owned(),
            "luminovia-portal".to_owned(),
        ),
        ("REGION".to_owned(), "local".to_owned()),
    ]);
    map.append(&mut fixed);
    Ok(map)
}
