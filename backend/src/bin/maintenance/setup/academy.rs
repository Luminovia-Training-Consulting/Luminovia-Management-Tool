use std::{
    ffi::OsString,
    net::Ipv4Addr,
    path::{Component, Path},
};

pub(crate) fn run(args: &[OsString]) -> Result<(), &'static str> {
    if args.len() != 5 {
        return Err("academy_runtime_arguments");
    }
    let root = args[0].to_str().ok_or("academy_runtime_path")?;
    let portal = args[1].to_str().ok_or("academy_runtime_origin")?;
    let installation = args[2].to_str().ok_or("academy_runtime_identity")?;
    let edition = args[3].to_str().ok_or("academy_runtime_identity")?;
    let bind = args[4].to_str().ok_or("academy_runtime_bind_address")?;
    if root.ends_with('/')
        || !root.starts_with('/')
        || !root
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-'))
        || root.contains("//")
        || Path::new(root)
            .components()
            .any(|c| !matches!(c, Component::RootDir | Component::Normal(_)))
    {
        return Err("academy_runtime_path");
    }
    if installation
        .parse::<luminovia_backend::identifiers::UserId>()
        .is_err()
        || installation != installation.to_ascii_lowercase()
        || !matches!(edition, "customer-self-hosted" | "customer-managed")
    {
        return Err("academy_runtime_identity");
    }
    let url = reqwest::Url::parse(portal).map_err(|_| "academy_runtime_origin")?;
    let host = url.host_str().ok_or("academy_runtime_origin")?;
    if url.scheme() != "https"
        || url.path() != "/"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || host.len() > 253
        || !domain(host)
    {
        return Err("academy_runtime_origin");
    }
    let bind: Ipv4Addr = bind.parse().map_err(|_| "academy_runtime_bind_address")?;
    let origin = url.origin().ascii_serialization();
    let project = format!("academy-{}", installation.replace('-', ""));
    let options = vec![
        "--output".into(),
        format!("{root}/runtime.env").into(),
        "--portal-origin".into(),
        origin.clone().into(),
        "--api-origin".into(),
        format!("{origin}/backend").into(),
        "--data-dir".into(),
        format!("{root}/data").into(),
        "--network".into(),
        format!("{project}-backend").into(),
    ];
    let parsed = super::options::parse(&options)?;
    let mut server = super::settings::server(&parsed)?;
    server.extend([
        ("COMPOSE_PROJECT_NAME".to_owned(), project.clone()),
        (
            "ACADEMY_INSTALLATION_ID".to_owned(),
            installation.to_owned(),
        ),
        ("ACADEMY_EDITION".to_owned(), edition.to_owned()),
        ("ACADEMY_BIND_ADDRESS".to_owned(), bind.to_string()),
        ("PORTAL_DOMAIN".to_owned(), host.to_owned()),
        ("PORTAL_WWW_DIR".to_owned(), format!("{root}/browser")),
        ("PORTAL_INVITES_ENABLED".to_owned(), "false".to_owned()),
        (
            "ACADEMY_NOTIFICATION_MAIL_ENABLED".to_owned(),
            "false".to_owned(),
        ),
        ("GLOBAL_S3_BUCKET".to_owned(), format!("{project}-files")),
        ("STORAGE_TENANT_ID".to_owned(), project),
        ("SMTP_SENDER_NAME".to_owned(), "Academy".to_owned()),
    ]);
    super::emit(&parsed, server)
}

fn domain(host: &str) -> bool {
    let mut labels = host.split('.');
    let all = labels.clone().count() >= 2
        && labels.clone().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
    all && labels
        .next_back()
        .is_some_and(|last| last.as_bytes()[0].is_ascii_lowercase())
}
