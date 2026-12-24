//! Initial provisioning only. Existing installations keep their own keys.
#[cfg(target_os = "linux")]
pub(crate) mod academy {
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
        // `describe` only admits `https://<domain>` origins without a port.
        let domain = identity
            .portal_origin
            .strip_prefix("https://")
            .ok_or("academy_runtime_origin")?
            .to_owned();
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
        let (output, parsed) = super::options::parse(&options)?;
        let mut server = super::settings::server(&parsed)?;
        server.extend([
            ("COMPOSE_PROJECT_NAME".to_owned(), project.clone()),
            (
                "ACADEMY_INSTALLATION_ID".to_owned(),
                identity.installation_id.to_owned(),
            ),
            ("ACADEMY_EDITION".to_owned(), identity.edition.to_owned()),
            ("ACADEMY_BIND_ADDRESS".to_owned(), bind.to_string()),
            ("PORTAL_DOMAIN".to_owned(), domain),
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
        super::emit(&output, &parsed, server)
    }
}
#[cfg(target_os = "linux")]
mod files {
    use super::super::relay_env::files::{exclusive, locked_directory};
    use std::{fs, path::Path};

    const BAD: &str = "could not safely create private configuration files";

    pub(super) fn write(
        path: &Path,
        server: &str,
        public: &str,
        notification: &str,
    ) -> Result<(), &'static str> {
        if !path.is_absolute() {
            return Err(BAD);
        }
        let parent = path.parent().ok_or(BAD)?;
        let (dir, base) = locked_directory(parent)?;
        let name = path.file_name().ok_or(BAD)?;
        let server_path = base.join(name);
        let mut public_name = name.to_owned();
        public_name.push(".public.env");
        let mut notification_name = name.to_owned();
        notification_name.push(".notification.env");
        let paths = [
            server_path,
            base.join(public_name),
            base.join(notification_name),
        ];
        for target in &paths {
            match fs::symlink_metadata(target) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                _ => return Err(BAD),
            }
        }
        let mut created = Vec::new();
        let result = (|| {
            for (target, contents) in paths.iter().zip([server, public, notification]) {
                exclusive(target, contents)?;
                created.push(target.clone());
            }
            dir.sync_all().map_err(|_| BAD)
        })();
        if result.is_err() {
            for target in created {
                let _ = fs::remove_file(target);
            }
            if let Err(sync_err) = dir.sync_all() {
                eprintln!("failed to sync setup config directory during rollback: {sync_err}");
            }
        }
        result
    }
}
mod keys {
    use base64::{
        Engine as _,
        engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    };
    use hmac::{Hmac, KeyInit, Mac};
    use luminovia_domain::api_key_prefix;
    use luminovia_domain::hex::encode_lower;
    use p256::ecdsa::{SigningKey, signature::Signer};
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::collections::BTreeMap;

    type HmacSha256 = Hmac<Sha256>;
    const ERR: &str = "key generation failed";

    pub(super) fn generate() -> Result<BTreeMap<String, String>, &'static str> {
        let jwt_secret = URL_SAFE_NO_PAD.encode(random(48)?);
        let signing = loop {
            if let Ok(k) = SigningKey::from_slice(&random(32)?) {
                break k;
            }
        };
        let point = signing.verifying_key().to_sec1_point(false);
        let mut raw_kid = random(16)?;
        raw_kid[6] = (raw_kid[6] & 0x0f) | 0x40;
        raw_kid[8] = (raw_kid[8] & 0x3f) | 0x80;
        let kid = format!(
            "{}-{}-{}-{}-{}",
            encode_lower(&raw_kid[..4]),
            encode_lower(&raw_kid[4..6]),
            encode_lower(&raw_kid[6..8]),
            encode_lower(&raw_kid[8..10]),
            encode_lower(&raw_kid[10..])
        );
        let public = json!({"kty":"EC","kid":kid,"use":"sig","key_ops":["verify"],"alg":"ES256","ext":true,"crv":"P-256","x":URL_SAFE_NO_PAD.encode(point.x().ok_or(ERR)?),"y":URL_SAFE_NO_PAD.encode(point.y().ok_or(ERR)?)});
        let mut private = public.clone();
        private["key_ops"] = json!(["sign", "verify"]);
        private["d"] = json!(URL_SAFE_NO_PAD.encode(signing.to_bytes()));
        let oct =
            json!({"kty":"oct","k":URL_SAFE_NO_PAD.encode(jwt_secret.as_bytes()),"alg":"HS256"});
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "clock unavailable")?
            .as_secs();
        let payload =
            |role: &str| json!({"role":role,"iss":"supabase","iat":now,"exp":now + 5*365*86400});
        let legacy = |role: &str| -> Result<String, &'static str> {
            let data = jwt_data(json!({"alg":"HS256","typ":"JWT"}), payload(role))?;
            let mut mac = HmacSha256::new_from_slice(jwt_secret.as_bytes()).map_err(|_| ERR)?;
            mac.update(data.as_bytes());
            Ok(format!(
                "{data}.{}",
                URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
            ))
        };
        let asymmetric = |role: &str| -> Result<String, &'static str> {
            let data = jwt_data(json!({"alg":"ES256","typ":"JWT","kid":kid}), payload(role))?;
            let sig: p256::ecdsa::Signature = signing.try_sign(data.as_bytes()).map_err(|_| ERR)?;
            Ok(format!("{data}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes())))
        };
        let opaque = |prefix: &str| -> Result<String, &'static str> {
            let mid = format!("{prefix}{}", &URL_SAFE_NO_PAD.encode(random(17)?)[..22]);
            let checksum = URL_SAFE_NO_PAD.encode(Sha256::digest(
                format!("supabase-self-hosted|{mid}").as_bytes(),
            ));
            Ok(format!("{mid}_{}", &checksum[..8]))
        };
        let mut out = BTreeMap::new();
        for (k, v) in [
            ("JWT_SECRET", jwt_secret.clone()),
            ("JWT_KEYS", json!([private, oct]).to_string()),
            ("JWT_JWKS", json!({"keys":[public,oct]}).to_string()),
            ("ANON_KEY", legacy("anon")?),
            ("SERVICE_ROLE_KEY", legacy("service_role")?),
            ("ANON_KEY_ASYMMETRIC", asymmetric("anon")?),
            ("SERVICE_ROLE_KEY_ASYMMETRIC", asymmetric("service_role")?),
            ("SUPABASE_PUBLISHABLE_KEY", opaque("sb_publishable_")?),
            ("SUPABASE_SECRET_KEY", opaque(api_key_prefix::SECRET)?),
        ] {
            out.insert(k.into(), v);
        }
        let relay_user = format!("relay-{}@internal.invalid", encode_lower(&random(12)?));
        let relay_pass = URL_SAFE_NO_PAD.encode(random(32)?);
        let relay_token = URL_SAFE_NO_PAD.encode(random(32)?);
        for (k, v) in [
            ("MAIL_RELAY_USERNAME", relay_user.clone()),
            ("MAIL_RELAY_PASSWORD", relay_pass.clone()),
            ("PORTAL_MAIL_RELAY_CONTROL_TOKEN", relay_token),
            ("SMTP_USER", relay_user),
            ("SMTP_PASS", relay_pass),
            ("POSTGRES_PASSWORD", encode_lower(&random(32)?)),
            ("SECRET_KEY_BASE", STANDARD.encode(random(48)?)),
            ("REALTIME_DB_ENC_KEY", encode_lower(&random(8)?)),
            ("DASHBOARD_PASSWORD", encode_lower(&random(32)?)),
            ("S3_PROTOCOL_ACCESS_KEY_ID", encode_lower(&random(16)?)),
            ("S3_PROTOCOL_ACCESS_KEY_SECRET", encode_lower(&random(32)?)),
        ] {
            out.insert(k.into(), v);
        }
        Ok(out)
    }
    fn jwt_data(header: Value, payload: Value) -> Result<String, &'static str> {
        let h = serde_json::to_vec(&header).map_err(|_| ERR)?;
        let p = serde_json::to_vec(&payload).map_err(|_| ERR)?;
        Ok(format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(h),
            URL_SAFE_NO_PAD.encode(p)
        ))
    }
    fn random(n: usize) -> Result<Vec<u8>, &'static str> {
        let mut b = vec![0; n];
        getrandom::fill(&mut b).map_err(|_| ERR)?;
        Ok(b)
    }
}
mod options {
    use reqwest::Url;
    #[cfg(target_os = "linux")]
    use std::{collections::HashSet, ffi::OsString, path::PathBuf};

    pub(super) struct Options {
        pub(super) portal: String,
        pub(super) api: String,
        pub(super) verify_path: String,
        pub(super) data: String,
        pub(super) network: String,
        pub(super) authenticator: bool,
        pub(super) security_notices: bool,
    }

    fn checked_url(value: &str, root_only: bool) -> Result<Url, &'static str> {
        let url = Url::parse(value).map_err(|_| "Expected an absolute HTTPS URL.")?;
        let path = url.path();
        let path_valid = path.starts_with('/')
            && path
                .bytes()
                .all(|b| b == b'/' || b == b'_' || b == b'-' || b.is_ascii_alphanumeric());
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !path_valid
            || (root_only && path != "/")
        {
            return Err(
                "Use HTTPS URLs without credentials, queries or fragments; frontend must be at its origin root.",
            );
        }
        Ok(url)
    }

    fn valid_data_dir(data: &str, allow_platform_absolute: bool) -> bool {
        if data.len() >= 2
            && data.starts_with('/')
            && data[1..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-'))
        {
            return true;
        }
        #[cfg(not(unix))]
        if allow_platform_absolute {
            return std::path::Path::new(data).is_absolute()
                && !data.contains(['\'', '\r', '\n', '\0']);
        }
        let _ = allow_platform_absolute;
        false
    }

    pub(super) struct BuildRequest<'a> {
        pub(super) portal_raw: &'a str,
        pub(super) api_raw: &'a str,
        pub(super) data: String,
        pub(super) network: String,
        pub(super) authenticator: bool,
        pub(super) security_notices: bool,
        pub(super) allow_platform_absolute: bool,
    }

    pub(super) fn build(req: BuildRequest<'_>) -> Result<Options, &'static str> {
        let BuildRequest {
            portal_raw,
            api_raw,
            data,
            network,
            authenticator,
            security_notices,
            allow_platform_absolute,
        } = req;
        let portal = checked_url(portal_raw, true)?;
        let api = checked_url(api_raw, false)?;
        if !valid_data_dir(&data, allow_platform_absolute) {
            return Err(
                "Data directory must be an absolute path without shell/control characters.",
            );
        }
        if network.is_empty()
            || network.len() > 63
            || !network.as_bytes()[0].is_ascii_alphanumeric()
            || !network
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        {
            return Err("Invalid Docker network name.");
        }
        if security_notices && !authenticator {
            return Err("Authenticator security notices require authenticator transport.");
        }
        let api = api.as_str().trim_end_matches('/').to_owned();
        let api_url = Url::parse(&api).map_err(|_| "Expected an absolute HTTPS URL.")?;
        let path = api_url.path().trim_end_matches('/');
        let verify_path = format!("{path}/auth/v1/verify");
        Ok(Options {
            portal: portal.origin().ascii_serialization(),
            api,
            verify_path,
            data,
            network,
            authenticator,
            security_notices,
        })
    }

    /// Parse `--generate-env` arguments into the private output path and options.
    #[cfg(target_os = "linux")]
    pub(super) fn parse(args: &[OsString]) -> Result<(PathBuf, Options), &'static str> {
        let mut values = std::collections::HashMap::<String, String>::new();
        let mut flags = HashSet::new();
        let mut i = 0;
        while i < args.len() {
            let key = args[i].to_str().ok_or("Invalid command line argument.")?;
            if !flags.insert(key.to_owned()) {
                return Err("Unknown or repeated argument.");
            }
            match key {
                "--enable-authenticator" | "--enable-authenticator-security-notices" => i += 1,
                "--output" | "--portal-origin" | "--api-origin" | "--data-dir" | "--network" => {
                    let value = args
                        .get(i + 1)
                        .and_then(|v| v.to_str())
                        .ok_or("Unknown argument or missing value.")?;
                    values.insert(key.to_owned(), value.to_owned());
                    i += 2;
                }
                _ => return Err("Unknown argument or missing value."),
            }
        }
        let output = PathBuf::from(
            values
                .get("--output")
                .ok_or("A private output filename is required.")?,
        );
        let portal = values
            .get("--portal-origin")
            .ok_or("Expected an absolute HTTPS URL.")?;
        let api = values
            .get("--api-origin")
            .ok_or("Expected an absolute HTTPS URL.")?;
        let data = values
            .get("--data-dir")
            .ok_or("Data directory must be an absolute path without shell/control characters.")?
            .clone();
        let network = values
            .get("--network")
            .cloned()
            .unwrap_or_else(|| "luminovia-portal-backend".into());
        let authenticator = flags.contains("--enable-authenticator");
        let security_notices = flags.contains("--enable-authenticator-security-notices");
        let options = build(BuildRequest {
            portal_raw: portal,
            api_raw: api,
            data,
            network,
            authenticator,
            security_notices,
            allow_platform_absolute: false,
        })?;
        Ok((output, options))
    }
}
mod settings {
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
            ("SMTP_HOST".to_owned(), "127.0.0.1".to_owned()),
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
}
use std::collections::BTreeMap;
#[cfg(target_os = "linux")]
use std::{ffi::OsString, fmt::Write};

pub(crate) struct CandidateEnvConfig {
    pub(crate) server: BTreeMap<String, String>,
    pub(crate) notification: BTreeMap<String, String>,
}

/// Generate an isolated in-memory self-host server and notification configuration
/// without spawning an external process.
pub(crate) fn candidate_configuration(
    portal_origin: &str,
    api_origin: &str,
    data_dir: &str,
    network: &str,
) -> Result<CandidateEnvConfig, &'static str> {
    let opts = options::build(options::BuildRequest {
        portal_raw: portal_origin,
        api_raw: api_origin,
        data: data_dir.to_owned(),
        network: network.to_owned(),
        authenticator: false,
        security_notices: false,
        allow_platform_absolute: true,
    })?;
    let server = settings::server(&opts)?;
    let notification_raw = super::relay_env::notification(&server)?;
    let notification = super::relay_env::plan::parse(&notification_raw)?;
    Ok(CandidateEnvConfig {
        server,
        notification,
    })
}

#[cfg(target_os = "linux")]
pub(crate) fn run(args: &[OsString]) -> Result<(), &'static str> {
    if matches!(args,[flag] if flag=="--help") {
        println!(
            "luminovia-maintenance --generate-env --output PRIVATE_FILE --portal-origin HTTPS_ORIGIN --api-origin HTTPS_BASE --data-dir DIRECTORY [--network NETWORK] [--enable-authenticator [--enable-authenticator-security-notices]]"
        );
        return Ok(());
    }
    let (output, o) = options::parse(args)?;
    emit(&output, &o, settings::server(&o)?)?;
    println!("Private server, browser and notification settings created.");
    Ok(())
}

#[cfg(target_os = "linux")]
fn render(values: &BTreeMap<String, String>) -> Result<String, &'static str> {
    let mut text = String::new();
    for (key, value) in values {
        if value.contains(['\'', '\r', '\n', '\0']) {
            return Err("invalid environment value");
        }
        writeln!(text, "{key}='{value}'").map_err(|_| "cannot encode environment")?;
    }
    Ok(text)
}

#[cfg(target_os = "linux")]
fn emit(
    output: &std::path::Path,
    o: &options::Options,
    server: BTreeMap<String, String>,
) -> Result<(), &'static str> {
    let notification = super::relay_env::notification(&server)?;
    let public = BTreeMap::from([
        ("VITE_SUPABASE_URL".into(), o.api.clone()),
        (
            "VITE_SUPABASE_PUBLISHABLE_KEY".into(),
            server
                .get("SUPABASE_PUBLISHABLE_KEY")
                .ok_or("publishable key missing")?
                .clone(),
        ),
    ]);
    files::write(output, &render(&server)?, &render(&public)?, &notification)
}
