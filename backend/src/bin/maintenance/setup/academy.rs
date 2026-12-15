use std::{ffi::OsString, net::Ipv4Addr};

pub(crate) fn run(args: &[OsString]) -> Result<(), &'static str> {
    if args.len() != 5 {
        return Err("academy_runtime_arguments");
    }
    let identity = crate::maintenance::academy::describe(&args[..4])?;
    let root = args[0].to_str().ok_or("academy_runtime_path")?;
    let bind: Ipv4Addr = args[4]
        .to_str()
        .and_then(|v| v.parse().ok())
        .ok_or("academy_runtime_bind_address")?;
    let project = identity.compose_project;
    let options = vec![
        "--output".into(),
        format!("{root}/runtime.env").into(),
        "--portal-origin".into(),
        identity.portal_origin.into(),
        "--api-origin".into(),
        identity.api_base_url.into(),
        "--data-dir".into(),
        identity.data_directory.into(),
        "--network".into(),
        identity.backend_network.into(),
    ];
    let parsed = super::options::parse(&options)?;
    let mut server = super::settings::server(&parsed)?;
    server.extend([
        ("COMPOSE_PROJECT_NAME".to_owned(), project.clone()),
        (
            "ACADEMY_INSTALLATION_ID".to_owned(),
            identity.installation_id.to_owned(),
        ),
        ("ACADEMY_EDITION".to_owned(), identity.edition.to_owned()),
        ("ACADEMY_BIND_ADDRESS".to_owned(), bind.to_string()),
        ("PORTAL_DOMAIN".to_owned(), identity.host),
        ("PORTAL_WWW_DIR".to_owned(), identity.browser_directory),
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
