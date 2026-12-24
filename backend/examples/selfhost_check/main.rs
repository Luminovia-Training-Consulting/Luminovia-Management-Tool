//! Exercise the real provisioner with fresh, private fixtures. No production
//! env file is read. Errors must not include generated configuration.
mod compose {
    use std::path::Path;

    use serde_json::Value;

    pub(super) fn auth(auth: &Value, enabled: bool, notices: bool) -> Result<(), &'static str> {
        let enabled = if enabled { "true" } else { "false" };
        let notices = if notices { "true" } else { "false" };
        let checks = [
            ("GOTRUE_MFA_TOTP_ENROLL_ENABLED", enabled),
            ("GOTRUE_MFA_TOTP_VERIFY_ENABLED", enabled),
            (
                "GOTRUE_MAILER_NOTIFICATIONS_MFA_FACTOR_ENROLLED_ENABLED",
                notices,
            ),
            (
                "GOTRUE_MAILER_NOTIFICATIONS_MFA_FACTOR_UNENROLLED_ENABLED",
                notices,
            ),
            (
                "GOTRUE_MAILER_TEMPLATES_MFA_FACTOR_ENROLLED_NOTIFICATION",
                "https://portal.example.invalid/mail-templates/authenticator-enrolled.html",
            ),
            (
                "GOTRUE_MAILER_TEMPLATES_MFA_FACTOR_UNENROLLED_NOTIFICATION",
                "https://portal.example.invalid/mail-templates/authenticator-unenrolled.html",
            ),
        ];
        for (key, expected) in checks {
            if auth.get(key).and_then(Value::as_str) != Some(expected) {
                return Err("authenticator environment settings do not match the requested mode");
            }
        }
        Ok(())
    }

    fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
        value.get(key).and_then(Value::as_str)
    }

    fn image_is_digest(image: &str) -> bool {
        let Some((name, digest)) = image.rsplit_once("@sha256:") else {
            return false;
        };
        !name.is_empty()
            && digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }

    fn volume_source_exists(volume: &Value, data_directory: &Path) -> bool {
        if text(volume, "type") != Some("bind") {
            return true;
        }
        let Some(source) = text(volume, "source") else {
            return false;
        };
        let source = Path::new(source);
        source.starts_with(data_directory) || source.exists()
    }

    pub(super) fn services(compose: &Value, data_directory: &Path) -> Result<(), &'static str> {
        let services = compose
            .get("services")
            .and_then(Value::as_object)
            .ok_or("compose services are missing")?;
        let mut names: Vec<_> = services.keys().map(String::as_str).collect();
        names.sort_unstable();
        let expected = [
            "api-gw", "auth", "db", "mailpit", "realtime", "rest", "storage",
        ];
        if names != expected {
            return Err("compose service set does not match the self-hosted stack");
        }

        for (name, service) in services {
            if !text(service, "image").is_some_and(image_is_digest) {
                return Err("a compose service image is not pinned by digest");
            }
            let healthcheck = service
                .get("healthcheck")
                .and_then(Value::as_object)
                .ok_or("a compose service healthcheck is missing")?;
            let expected_start = match name.as_str() {
                "mailpit" => "30s",
                _ => "1m0s",
            };
            if healthcheck.get("interval").and_then(Value::as_str) != Some("30s")
                || healthcheck.get("start_interval").and_then(Value::as_str) != Some("5s")
                || healthcheck.get("start_period").and_then(Value::as_str) != Some(expected_start)
                || healthcheck.get("timeout").and_then(Value::as_str) != Some("5s")
                || healthcheck.get("retries").and_then(Value::as_u64) != Some(3)
            {
                return Err("a compose service healthcheck does not match the required bounds");
            }

            let ports = service.get("ports").and_then(Value::as_array);
            if name == "mailpit" || name == "auth" {
                let ports = ports.ok_or("a loopback service port is missing")?;
                if ports.len() != 1
                    || text(&ports[0], "host_ip") != Some("127.0.0.1")
                    || ports[0].get("target").and_then(Value::as_u64)
                        != Some(if name == "mailpit" { 8025 } else { 2526 })
                {
                    return Err("a published service port is not restricted to loopback");
                }
            } else if ports.is_some_and(|ports| !ports.is_empty()) {
                return Err("an unexpected host port is published");
            }

            if let Some(volumes) = service.get("volumes") {
                let volumes = volumes
                    .as_array()
                    .ok_or("a compose volume list is malformed")?;
                for volume in volumes {
                    if !volume_source_exists(volume, data_directory) {
                        return Err("a bind mount source is missing");
                    }
                }
            }
        }
        Ok(())
    }
}
mod gateway;
mod keys {
    use super::Env;
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use hmac::{Hmac, KeyInit, Mac};
    use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
    use reqwest::Url;
    use sha2::{Digest, Sha256};

    type HmacSha256 = Hmac<Sha256>;

    fn value<'a>(env: &'a Env, key: &str) -> Result<&'a str, &'static str> {
        env.get(key)
            .map(String::as_str)
            .ok_or("missing selfhost setting")
    }

    fn jwt_parts(token: &str) -> Result<(&str, &str, &str), &'static str> {
        let mut parts = token.split('.');
        let header = parts.next().ok_or("invalid selfhost token")?;
        let payload = parts.next().ok_or("invalid selfhost token")?;
        let signature = parts.next().ok_or("invalid selfhost token")?;
        if parts.next().is_some() || header.is_empty() || payload.is_empty() || signature.is_empty()
        {
            return Err("invalid selfhost token");
        }
        Ok((header, payload, signature))
    }

    fn json_segment(segment: &str) -> Result<serde_json::Value, &'static str> {
        let bytes = URL_SAFE_NO_PAD
            .decode(segment)
            .map_err(|_| "invalid selfhost token")?;
        serde_json::from_slice(&bytes).map_err(|_| "invalid selfhost token")
    }

    fn role_token(token: &str, role: &str, secret: &[u8]) -> Result<(), &'static str> {
        let (header, payload, signature) = jwt_parts(token)?;
        if json_segment(header)?["alg"] != "HS256" || json_segment(payload)?["role"] != role {
            return Err("invalid selfhost token");
        }
        let mut mac = HmacSha256::new_from_slice(secret).map_err(|_| "invalid selfhost token")?;
        mac.update(format!("{header}.{payload}").as_bytes());
        let signature = URL_SAFE_NO_PAD
            .decode(signature)
            .map_err(|_| "invalid selfhost token")?;
        mac.verify_slice(&signature)
            .map_err(|_| "invalid selfhost token")
    }

    fn asymmetric_role_token(
        token: &str,
        role: &str,
        key: &VerifyingKey,
        kid: &str,
    ) -> Result<(), &'static str> {
        let (header, payload, signature) = jwt_parts(token)?;
        let metadata = json_segment(header)?;
        if metadata["alg"] != "ES256"
            || metadata["kid"] != kid
            || json_segment(payload)?["role"] != role
        {
            return Err("invalid selfhost token");
        }
        let signature_bytes = URL_SAFE_NO_PAD
            .decode(signature)
            .map_err(|_| "invalid selfhost token")?;
        let signature =
            Signature::from_slice(&signature_bytes).map_err(|_| "invalid selfhost token")?;
        key.verify(format!("{header}.{payload}").as_bytes(), &signature)
            .map_err(|_| "invalid selfhost token")
    }

    pub(super) fn check(server: &Env, public: &Env) -> Result<(), &'static str> {
        let secret = value(server, "JWT_SECRET")?;
        for (name, role) in [("ANON_KEY", "anon"), ("SERVICE_ROLE_KEY", "service_role")] {
            role_token(value(server, name)?, role, secret.as_bytes())?;
        }

        let jwks: serde_json::Value = serde_json::from_str(value(server, "JWT_JWKS")?)
            .map_err(|_| "invalid selfhost key set")?;
        let private_keys: serde_json::Value = serde_json::from_str(value(server, "JWT_KEYS")?)
            .map_err(|_| "invalid selfhost key set")?;
        let keys = jwks["keys"].as_array().ok_or("invalid selfhost key set")?;
        let private = private_keys.as_array().ok_or("invalid selfhost key set")?;
        let ec = keys.first().ok_or("invalid selfhost key set")?;
        let kid = ec["kid"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("invalid selfhost key id")?;
        let oct = keys.get(1).ok_or("invalid selfhost key set")?;
        if URL_SAFE_NO_PAD
            .decode(oct["k"].as_str().ok_or("invalid selfhost key set")?)
            .map_err(|_| "invalid selfhost key set")?
            != secret.as_bytes()
            || ec["kty"] != "EC"
            || ec["crv"] != "P-256"
            || ec.get("d").is_some()
            || private.first().and_then(|v| v.get("kid")) != ec.get("kid")
        {
            return Err("invalid selfhost key set");
        }
        let x = URL_SAFE_NO_PAD
            .decode(ec["x"].as_str().ok_or("invalid selfhost key set")?)
            .map_err(|_| "invalid selfhost key set")?;
        let y = URL_SAFE_NO_PAD
            .decode(ec["y"].as_str().ok_or("invalid selfhost key set")?)
            .map_err(|_| "invalid selfhost key set")?;
        if x.len() != 32 || y.len() != 32 {
            return Err("invalid selfhost key set");
        }
        let mut point = Vec::with_capacity(65);
        point.push(4);
        point.extend_from_slice(&x);
        point.extend_from_slice(&y);
        let verifying_key =
            VerifyingKey::from_sec1_bytes(&point).map_err(|_| "invalid selfhost key set")?;
        for (name, role) in [
            ("ANON_KEY_ASYMMETRIC", "anon"),
            ("SERVICE_ROLE_KEY_ASYMMETRIC", "service_role"),
        ] {
            asymmetric_role_token(value(server, name)?, role, &verifying_key, kid)?;
        }

        for name in ["SUPABASE_PUBLISHABLE_KEY", "SUPABASE_SECRET_KEY"] {
            let key = value(server, name)?;
            let cut = key.len().checked_sub(9).ok_or("invalid selfhost key")?;
            if !key.is_char_boundary(cut) || key.as_bytes().get(cut) != Some(&b'_') {
                return Err("invalid selfhost key");
            }
            let suffix = &key[cut + 1..];
            let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(
                format!("supabase-self-hosted|{}", &key[..cut]).as_bytes(),
            ));
            if suffix.len() != 8 || suffix != &expected[..8] {
                return Err("invalid selfhost key");
            }
        }

        if value(server, "API_EXTERNAL_URL")? != "https://portal.example.invalid/backend/auth/v1" {
            return Err("invalid selfhost URL");
        }
        let auth_url =
            Url::parse(value(server, "API_EXTERNAL_URL")?).map_err(|_| "invalid selfhost URL")?;
        for name in [
            "MAILER_URLPATHS_INVITE",
            "MAILER_URLPATHS_CONFIRMATION",
            "MAILER_URLPATHS_RECOVERY",
            "MAILER_URLPATHS_EMAIL_CHANGE",
        ] {
            let resolved = auth_url
                .join(value(server, name)?)
                .map_err(|_| "invalid selfhost URL")?;
            if resolved.path() != "/backend/auth/v1/verify" {
                return Err("invalid selfhost URL");
            }
        }
        let service_role = value(server, "SERVICE_ROLE_KEY")?;
        let secret_key = value(server, "SUPABASE_SECRET_KEY")?;
        if public
            .keys()
            .map(String::as_str)
            .ne(["VITE_SUPABASE_PUBLISHABLE_KEY", "VITE_SUPABASE_URL"])
            || public
                .values()
                .any(|entry| entry.contains(service_role) || entry.contains(secret_key))
        {
            return Err("invalid public selfhost environment");
        }

        for (name, expected) in [
            ("SMTP_HOST", "127.0.0.1"),
            ("SMTP_PORT", "2525"),
            ("SMTP_ADMIN_EMAIL", "no-reply@example.invalid"),
            ("SMTP_USER", value(server, "MAIL_RELAY_USERNAME")?),
            ("SMTP_PASS", value(server, "MAIL_RELAY_PASSWORD")?),
            ("PORTAL_MAIL_RELAY_URL", "http://mail-relay:8080"),
            ("PORTAL_TOTP_ENABLED", "false"),
            ("PORTAL_TOTP_SECURITY_MAIL_ENABLED", "false"),
        ] {
            if value(server, name)? != expected {
                return Err("invalid selfhost mail settings");
            }
        }
        let username = value(server, "MAIL_RELAY_USERNAME")?;
        let password = value(server, "MAIL_RELAY_PASSWORD")?;
        let control = value(server, "PORTAL_MAIL_RELAY_CONTROL_TOKEN")?;
        let valid_username = username
            .strip_prefix("relay-")
            .and_then(|s| s.strip_suffix("@internal.invalid"))
            .is_some_and(|middle| {
                middle.len() == 24
                    && middle
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            });
        if !valid_username || password.len() < 40 || control.len() < 40 {
            return Err("invalid selfhost mail settings");
        }
        Ok(())
    }
}
mod policy {
    use super::Env;
    use serde_json::Value;

    fn field<'a>(value: &'a Value, key: &str) -> Result<&'a Value, &'static str> {
        value
            .get(key)
            .ok_or("Self-hosted configuration is missing a required field.")
    }
    fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, &'static str> {
        field(value, key)?
            .as_str()
            .ok_or("Self-hosted configuration has an invalid field type.")
    }
    fn service<'a>(compose: &'a Value, name: &str) -> Result<&'a Value, &'static str> {
        field(field(compose, "services")?, name)
    }
    fn environment<'a>(compose: &'a Value, name: &str) -> Result<&'a Value, &'static str> {
        field(service(compose, name)?, "environment")
    }
    fn exact(value: Result<&str, &'static str>, expected: &str) -> Result<(), &'static str> {
        if value? == expected {
            Ok(())
        } else {
            Err("Self-hosted configuration failed a security policy check.")
        }
    }
    pub(super) fn check(compose: &Value, server: &Env) -> Result<(), &'static str> {
        // The readiness probe must reach Envoy's bound private listener.
        if field(field(service(compose, "api-gw")?, "healthcheck")?, "test")?
            != &serde_json::json!(["CMD-SHELL", "timeout 1 bash -c '</dev/tcp/127.0.0.1/8000'"])
        {
            return Err("Gateway readiness probe is invalid.");
        }

        let auth = environment(compose, "auth")?;
        for (name, value) in [
            ("GOTRUE_LOG_LEVEL", "warn"),
            ("GOTRUE_DISABLE_SIGNUP", "true"),
            ("GOTRUE_PASSWORD_MIN_LENGTH", "8"),
            (
                "GOTRUE_PASSWORD_REQUIRED_CHARACTERS",
                "ABCDEFGHIJKLMNOPQRSTUVWXYZ:abcdefghijklmnopqrstuvwxyz:0123456789:!@#$$%^&*()_+-=[]{}|;\\:,.<>?/",
            ),
            ("GOTRUE_EXTERNAL_ANONYMOUS_USERS_ENABLED", "false"),
            ("GOTRUE_EXTERNAL_PHONE_ENABLED", "false"),
            ("GOTRUE_MFA_TOTP_ENROLL_ENABLED", "false"),
            ("GOTRUE_MFA_TOTP_VERIFY_ENABLED", "false"),
            ("GOTRUE_MFA_PHONE_ENROLL_ENABLED", "false"),
            ("GOTRUE_MFA_PHONE_VERIFY_ENABLED", "false"),
            ("GOTRUE_MFA_WEB_AUTHN_ENROLL_ENABLED", "false"),
            ("GOTRUE_MFA_WEB_AUTHN_VERIFY_ENABLED", "false"),
            ("GOTRUE_MAILER_AUTOCONFIRM", "false"),
            ("GOTRUE_SMTP_HOST", "127.0.0.1"),
            ("GOTRUE_SMTP_PORT", "2525"),
        ] {
            exact(text(auth, name), value)?;
        }
        if Some(text(auth, "GOTRUE_SMTP_USER")?)
            != server.get("MAIL_RELAY_USERNAME").map(String::as_str)
            || Some(text(auth, "GOTRUE_SMTP_PASS")?)
                != server.get("MAIL_RELAY_PASSWORD").map(String::as_str)
        {
            return Err("SMTP settings do not match the generated server configuration.");
        }

        let services = field(compose, "services")?
            .as_object()
            .ok_or("Self-hosted services map is invalid.")?;
        if services.get("functions").is_some() {
            return Err("Retired Edge functions service must not be present.");
        }
        for (name, definition) in services {
            let name_lower = name.to_ascii_lowercase();
            let def_lower = definition.to_string().to_ascii_lowercase();
            if name_lower.contains("scanner")
                || name_lower.contains("clamav")
                || def_lower.contains("scanner")
                || def_lower.contains("clamav")
            {
                return Err("Scanner services must not be present in self-hosted configuration.");
            }
        }
        if server
            .get("PORTAL_WEBSITE_ENQUIRIES_ENABLED")
            .map(String::as_str)
            != Some("false")
        {
            return Err("Website enquiry integration must be disabled.");
        }
        exact(
            text(
                environment(compose, "storage")?,
                "ENABLE_IMAGE_TRANSFORMATION",
            ),
            "false",
        )?;
        Ok(())
    }
}
mod routes;
mod standalone {
    //! Exercise the package renderer and installed verifier together. A Deno
    //! profile switch on the source tree is not a standalone release.
    use super::{Check, artifact, compose, gateway_mount, render_stack};
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::{
        collections::BTreeSet,
        fs,
        io::Write,
        path::Path,
        process::{Command, Stdio},
    };

    fn invoke(bin: &Path, args: &[&str], input: &[u8]) -> Check<Vec<u8>> {
        let mut child = Command::new(bin)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "could not launch native verifier")?;
        let sent = child
            .stdin
            .take()
            .ok_or("missing verification input")?
            .write_all(input);
        let output = child
            .wait_with_output()
            .map_err(|_| "could not collect native proof")?;
        if sent.is_err() || !output.status.success() {
            return Err("standalone release verification failed");
        }
        Ok(output.stdout)
    }

    fn check_mounts(db: &Value, base: &Value, sources: &BTreeSet<String>) -> Check<()> {
        // The unexpanded base was checked against the exact release mount policy.
        // In the effective overlay each selected file must retain that destination.
        let mut remaining = sources.clone();
        let original = base["volumes"].as_array().ok_or("missing source mounts")?;
        for mount in db["volumes"].as_array().ok_or("missing database volumes")? {
            let target = mount["target"].as_str().ok_or("missing volume target")?;
            if !target.starts_with("/docker-entrypoint-initdb.d") {
                continue;
            }
            let source = mount["source"]
                .as_str()
                .ok_or("missing initializer source")?;
            if mount["type"] != "bind"
                || !remaining.remove(source)
                || !original
                    .iter()
                    .any(|entry| entry["source"] == source && entry["target"] == target)
            {
                return Err("unreviewed or duplicate standalone initializer");
            }
        }
        if !remaining.is_empty() {
            return Err("standalone initializer missing");
        }
        Ok(())
    }

    pub(super) fn check(
        bin: &Path,
        here: &Path,
        env: &Path,
        dir: &Path,
        legacy: &Value,
    ) -> Check<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .ok_or("missing repository root")?;
        let planner = artifact(
            &root.join("scripts/revamp/migration-history"),
            "migration-history",
            &[],
        )?;
        let templates = root.join("backend/crates/luminovia-ops/src/maintenance");
        let file = |p: &Path| fs::read_to_string(p).map_err(|_| "missing standalone template");
        let inputs = [
            file(&here.join("compose.yml"))?,
            file(&templates.join("native-relay.yml"))?,
            file(&templates.join("native-health.yml"))?,
        ];
        let plan = invoke(
            &planner,
            &["compose", "5"],
            &serde_json::to_vec(&inputs).map_err(|_| "invalid templates")?,
        )?;
        let proof = invoke(bin, &["--verify-native-compose"], &plan)?;
        let gateway = templates.join("native-gateway.yml");
        let admin = templates.join("native-mail-admin.yml");
        let digest = |p: &Path| {
            file(p).map(|s| luminovia_backend::hex::encode_lower(&Sha256::digest(s.as_bytes())))
        };
        let expected = format!(
            "native-compose-v1 {} {}\n",
            digest(&gateway)?,
            digest(&admin)?
        );
        if proof != expected.as_bytes() {
            return Err("standalone overlay digests differ");
        }

        let scripts: Value = serde_json::from_slice(&invoke(
            &planner,
            &["release-bootstrap", super::text(root)?, "5"],
            &[],
        )?)
        .map_err(|_| "invalid bootstrap inventory")?;
        let sources: BTreeSet<_> = scripts
            .as_object()
            .ok_or("missing bootstrap map")?
            .keys()
            .map(|path| root.join(path).to_string_lossy().into_owned())
            .collect();
        if sources.is_empty() {
            return Err("empty bootstrap inventory");
        }

        let standalone = dir.join("standalone.yml");
        fs::write(&standalone, plan).map_err(|_| "cannot stage standalone plan")?;
        // The generator has already passed mode, opt-in and non-overwrite checks.
        // Append only fictional identifiers to its private temporary file.
        const SETTINGS: &str = concat!(
            "\nPORTAL_RUST_STORAGE_ONLY=1\n",
            "PORTAL_RUST_MAIL_GID=11001\n",
            "PORTAL_RUST_REMOVAL_GID=11002\n",
            "PORTAL_RUST_REMOVAL_UID=10002\n",
            "PORTAL_RUST_INSTALLATION_ID=00000000-0000-4000-8000-000000000001\n",
        );
        fs::OpenOptions::new()
            .append(true)
            .open(env)
            .and_then(|mut file| file.write_all(SETTINGS.as_bytes()))
            .map_err(|_| "cannot stage native settings")?;
        let finance = here
            .parent()
            .ok_or("missing hostinger parent")?
            .join("finance");
        let stack = render_stack(
            here,
            Some(env),
            &[
                &standalone,
                &finance.join("native-removal-auth.yml"),
                &finance.join("native-mail.yml"),
                &admin,
                &gateway,
                &finance.join("native-database.yml"),
            ],
        )?;
        gateway_mount(here, &stack)?;
        let services = stack["services"]
            .as_object()
            .ok_or("missing standalone services")?;
        let mut expected = legacy["services"]
            .as_object()
            .ok_or("missing original services")?
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        expected.insert("mail-relay");
        expected.insert("removal-auth");
        if services.keys().map(String::as_str).collect::<BTreeSet<_>>() != expected {
            return Err("unexpected standalone service set");
        }
        let db = &services["db"];
        check_mounts(db, &legacy["services"]["db"], &sources)?;
        let relay = &services["mail-relay"];
        if relay["entrypoint"] != serde_json::json!(["/app/luminovia-worker"])
            || relay["command"] != serde_json::json!(["--mail-relay"])
            || relay["environment"]["PORTAL_RUST_MAIL_WORKER"] != "1"
            || relay["environment"]["PORTAL_RUST_MAIL_ADMIN_INGRESS"] != "1"
            || relay["environment"]["PORTAL_MAIL_RELAY_SERVICE_KEY"] != ""
            || relay["read_only"] != true
            || relay["network_mode"] != "service:auth"
            || services["removal-auth"]["entrypoint"]
                != serde_json::json!(["/app/luminovia-removal-auth"])
            || db["environment"]["PORTAL_RUST_STORAGE_ONLY"] != "1"
        {
            return Err("standalone worker settings mismatch");
        }
        let health = db["healthcheck"]["test"].to_string();
        if !health.contains("pg_isready")
            || health.contains("psql")
            || health.contains("maintenance.schedule")
        {
            return Err("standalone scheduler healthcheck mismatch");
        }
        for service in services.values() {
            if service["ports"]
                .as_array()
                .is_some_and(|ports| ports.iter().any(|port| port["host_ip"] != "127.0.0.1"))
            {
                return Err("public standalone service port");
            }
        }
        compose::auth(&services["auth"]["environment"], false, false)
    }

    #[test]
    fn rejects_missing_extra_or_duplicate_bootstrap_sources() {
        use serde_json::json;
        let expected = BTreeSet::from(["/fixture/one".to_owned()]);
        let mount = json!({"type":"bind","source":"/fixture/one","target":"/docker-entrypoint-initdb.d/migrations/one"});
        let base = json!({"volumes":[mount]});
        let valid = |list: Value| check_mounts(&json!({"volumes":list}), &base, &expected).is_ok();
        assert!(valid(json!([mount])));
        assert!(!valid(json!([])));
        assert!(!valid(json!([mount, mount])));
        let mut other = mount.clone();
        other["source"] = json!("/other");
        assert!(!valid(json!([mount, other])));
        other["source"] = mount["source"].clone();
        other["target"] = json!("/docker-entrypoint-initdb.d/early");
        assert!(!valid(json!([other])));
    }
}
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
type Env = BTreeMap<String, String>;
type Check<T> = Result<T, &'static str>;
const PORTAL: &str = "https://portal.example.invalid";
const API: &str = "https://portal.example.invalid/backend";
const TOTP: &str = "--enable-authenticator";
const NOTICES: &str = "--enable-authenticator-security-notices";

fn docker(args: &[&str], timeout_seconds: u64) -> Check<String> {
    // Limit both runtime and output. Never include Docker's diagnostic stream
    // in the error: Compose may echo interpolation values on failure.
    let mut child = Command::new("timeout")
        .args(["--kill-after=5s", &format!("{timeout_seconds}s"), "docker"])
        .args(args)
        .env_remove("PORTAL_TOTP_ENABLED")
        .env_remove("PORTAL_TOTP_SECURITY_MAIL_ENABLED")
        .env_remove("COMPOSE_PROFILES")
        .env_remove("COMPOSE_FILE")
        .env_remove("PORTAL_RUST_STORAGE_ONLY")
        .env_remove("PORTAL_RUST_INSTALLATION_ID")
        .env_remove("PORTAL_RUST_MAIL_GID")
        .env_remove("PORTAL_RUST_REMOVAL_GID")
        .env_remove("PORTAL_RUST_REMOVAL_UID")
        .env("PORTAL_DOMAIN", "portal.example.invalid")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "cannot start bounded Docker command")?;
    let limit = 8 * 1024 * 1024;
    let mut bytes = Vec::new();
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("missing Docker stdout pipe");
    };
    let read = stdout.take(limit + 1).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() as u64 > limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err("invalid or oversized Docker response");
    }
    if !child.wait().is_ok_and(|s| s.success()) {
        return Err("Docker command failed, output withheld");
    }
    String::from_utf8(bytes).map_err(|_| "invalid Docker output")
}

fn text(path: &Path) -> Check<&str> {
    path.to_str().ok_or("expected UTF-8 path")
}
fn render(here: &Path, file: Option<&Path>, native: bool) -> Check<Value> {
    let conf = here.join("compose.yml");
    let overlay = here.join("compose.native.yml");
    let mut files = vec![conf.as_path()];
    if native {
        files.push(&overlay);
    }
    render_stack(here, file, &files)
}

fn render_stack(here: &Path, file: Option<&Path>, files: &[&Path]) -> Check<Value> {
    let mut args = vec![
        "compose",
        "--project-directory",
        text(here)?,
        "--env-file",
        text(file.unwrap_or(Path::new("/dev/null")))?,
    ];
    for file in files {
        args.extend(["-f", text(file)?]);
    }
    args.extend(["config", "--format", "json"]);
    serde_json::from_str(&docker(&args, 60)?).map_err(|_| "invalid rendered Compose document")
}

fn parse(data: &str) -> Check<Env> {
    let mut values = Env::new();
    for line in data.lines() {
        let (key, quoted) = line.split_once('=').ok_or("invalid environment line")?;
        let value = quoted
            .strip_prefix('\'')
            .and_then(|v| v.strip_suffix('\''))
            .ok_or("unquoted environment value")?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            || value.contains(['\'', '\0', '\r'])
            || values.insert(key.into(), value.into()).is_some()
        {
            return Err("invalid or repeated environment key");
        }
    }
    Ok(values)
}

fn binary() -> Check<PathBuf> {
    if let Some(path) = env::var_os("LUMINOVIA_MAINTENANCE_BINARY") {
        let path = PathBuf::from(path);
        if !path.is_absolute() || !path.is_file() {
            return Err("expected absolute maintenance binary path");
        }
        return Ok(path);
    }
    artifact(
        Path::new(env!("CARGO_MANIFEST_DIR")),
        "luminovia-maintenance",
        &["--features", "finance-db"],
    )
}

fn artifact(dir: &Path, name: &str, options: &[&str]) -> Check<PathBuf> {
    // Cargo supplies the selected target directory and toolchain. Resolve
    // the actual artifact from its build messages instead of guessing it.
    let output = Command::new(env!("CARGO"))
        .current_dir(dir)
        .args(["build", "--locked", "--bin", name, "--message-format=json"])
        .args(options)
        .output()
        .map_err(|_| "could not start Cargo")?;
    if !output.status.success() {
        return Err("failed to build selfhost verification tool");
    }
    output
        .stdout
        .split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find(|row| row["reason"] == "compiler-artifact" && row["target"]["name"] == name)
        .and_then(|row| row["executable"].as_str().map(PathBuf::from))
        .ok_or("missing verification artifact")
}
fn generate(
    bin: &Path,
    out: &Path,
    portal: &str,
    api: &str,
    data: &Path,
    flags: &[&str],
) -> Check<bool> {
    let status = Command::new(bin)
        .env_clear()
        .args([
            "--generate-env",
            "--output",
            text(out)?,
            "--portal-origin",
            portal,
            "--api-origin",
            api,
            "--data-dir",
            text(data)?,
        ])
        .args(flags)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "cannot run provisioner")?;
    match status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err("provisioner terminated unexpectedly"),
    }
}
fn files(out: &Path) -> Check<[PathBuf; 3]> {
    let path = text(out)?;
    Ok([
        out.to_owned(),
        format!("{path}.public.env").into(),
        format!("{path}.notification.env").into(),
    ])
}
#[cfg(unix)]
fn is_private_file(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o777 == 0o600
}

#[cfg(not(unix))]
fn is_private_file(_meta: &fs::Metadata) -> bool {
    false
}

fn read(path: &Path) -> Check<String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "missing generated file")?;
    if !meta.is_file() || !is_private_file(&meta) || meta.len() > 1024 * 1024 {
        return Err("unsafe generated file");
    }
    fs::read_to_string(path).map_err(|_| "unreadable generated configuration")
}
fn validate_native(here: &Path, legacy: &Value, native: &Value) -> Check<()> {
    let services = native["services"]
        .as_object()
        .ok_or("missing native services")?;
    let baseline = legacy["services"]
        .as_object()
        .ok_or("missing baseline services")?;
    if baseline.contains_key("functions")
        || services.contains_key("functions")
        || services.len() != baseline.len()
    {
        return Err("native profile must not contain the retired Edge service");
    }
    for (name, service) in services {
        if baseline
            .get(name)
            .is_none_or(|v| v["image"] != service["image"])
        {
            return Err("unexpected native service image");
        }
        if service["volumes"].as_array().is_some_and(|vols| {
            vols.iter().any(|v| {
                v["target"]
                    .as_str()
                    .is_some_and(|t| t.starts_with("/home/deno/"))
            })
        }) {
            return Err("unexpected Edge mount in native profile");
        }
    }
    gateway_mount(here, native)
}

fn gateway_mount(here: &Path, native: &Value) -> Check<()> {
    let source = here.join("envoy/cds.native.yaml");
    let mounts = native["services"]["api-gw"]["volumes"]
        .as_array()
        .ok_or("missing gateway mounts")?;
    let mut found = mounts
        .iter()
        .filter(|v| v["target"] == "/etc/envoy/cds.yaml");
    let mount = found.next().ok_or("missing native clusters")?;
    if found.next().is_some()
        || mount["type"] != "bind"
        || mount["source"] != text(&source)?
        || mount["read_only"] != true
    {
        return Err("native cluster mount must be unique and read-only");
    }
    Ok(())
}

fn check_inputs(bin: &Path, dir: &Path, data: &Path) -> Check<()> {
    for (portal, api, directory, flags) in [
        ("http://portal.example.invalid", API, data, &[][..]),
        (
            PORTAL,
            "https://user:password@portal.example.invalid/backend",
            data,
            &[],
        ),
        ("https://portal.example.invalid/path", API, data, &[]),
        (PORTAL, API, Path::new("relative"), &[]),
        (PORTAL, API, data, &[NOTICES]),
        (PORTAL, API, data, &[TOTP, TOTP]),
        (PORTAL, API, data, &[TOTP, "true"]),
    ] {
        let out = dir.join("invalid.env");
        if generate(bin, &out, portal, api, directory, flags)?
            || files(&out)?
                .iter()
                .any(|p| !matches!(p.try_exists(), Ok(false)))
        {
            return Err("invalid generator arguments accepted or wrote files");
        }
    }
    Ok(())
}

#[cfg(unix)]
fn create_private_workspace() -> Check<tempfile::TempDir> {
    use std::os::unix::fs::PermissionsExt;
    tempfile::Builder::new()
        .prefix("luminovia-selfhost-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .map_err(|_| "cannot create private workspace")
}

#[cfg(not(unix))]
fn create_private_workspace() -> Check<tempfile::TempDir> {
    Err("selfhost_check requires Unix file permissions and /dev/null")
}

fn validate(routing: bool) -> Check<()> {
    let temp = create_private_workspace()?;
    let bin = binary()?;
    let here = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("missing repository root")?
        .join("deploy/hostinger/selfhost");
    let dir = temp.path();
    let data = dir.join("data");
    check_inputs(&bin, dir, &data)?;
    for (name, flags, enabled, notices) in [
        ("default.env", &[][..], false, false),
        ("transport.env", &[TOTP], true, false),
        ("enabled.env", &[TOTP, NOTICES], true, true),
    ] {
        let out = dir.join(name);
        if !generate(&bin, &out, PORTAL, API, &data, flags)? {
            return Err("environment generation failed");
        }
        let paths = files(&out)?;
        let original = paths.iter().map(|p| read(p)).collect::<Check<Vec<_>>>()?;
        let server = parse(&original[0])?;
        if server.get("PORTAL_TOTP_ENABLED") != Some(&enabled.to_string())
            || server.get("PORTAL_TOTP_SECURITY_MAIL_ENABLED") != Some(&notices.to_string())
        {
            return Err("unexpected authenticator defaults");
        }
        let base = render(&here, Some(&out), false)?;
        compose::auth(&base["services"]["auth"]["environment"], enabled, notices)?;
        if enabled {
            continue;
        }
        let browser = parse(&original[1])?;
        keys::check(&server, &browser)?;
        if browser.get("VITE_SUPABASE_URL").map(String::as_str) != Some(API)
            || browser.get("VITE_SUPABASE_PUBLISHABLE_KEY")
                != server.get("SUPABASE_PUBLISHABLE_KEY")
        {
            return Err("browser configuration mismatch");
        }
        if !original[2].contains("PORTAL_NOTIFICATION_MAIL_ENABLED='false'")
            || !original[2].contains(&server["MAIL_RELAY_PASSWORD"])
            || !original[2].contains(&server["SERVICE_ROLE_KEY"])
            || original[1].contains(&server["MAIL_RELAY_PASSWORD"])
            || original[1].contains(&server["PORTAL_MAIL_RELAY_CONTROL_TOKEN"])
        {
            return Err("notification or public configuration mismatch");
        }
        if generate(&bin, &out, PORTAL, API, &data, flags)? {
            return Err("generator allowed an overwrite");
        }
        for (path, before) in paths.iter().zip(original) {
            if read(path)? != before {
                return Err("generator changed an existing file");
            }
        }
        compose::services(&base, &data)?;
        policy::check(&base, &server)?;
        let native = render(&here, Some(&out), true)?;
        validate_native(&here, &base, &native)?;
        compose::auth(&native["services"]["auth"]["environment"], false, false)?;
        standalone::check(&bin, &here, &out, dir, &base)?;
        if routing {
            let image = base["services"]["api-gw"]["image"]
                .as_str()
                .ok_or("missing gateway image")?;
            gateway::check(&here, dir, &server, image)?;
        }
    }
    let web = render(
        here.parent().ok_or("missing hostinger directory")?,
        None,
        false,
    )?
    .to_string()
    .to_ascii_lowercase();
    if web.contains("clamav") || web.contains("scanner") {
        return Err("unexpected web scanner configuration");
    }
    Ok(())
}

fn main() -> Check<()> {
    let routing = match env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--gateway-routing" => true,
        _ => return Err("expected optional --gateway-routing"),
    };
    validate(routing)?;
    println!(
        "PASS: private generation, JWT signatures, public key separation, legacy, transitional and schema-5 Compose, authentication and web isolation"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_environment_files_are_rejected() {
        for value in [
            "KEY=plaintext",
            "KEY='one'\nKEY='two'",
            "KEY='invalid'quote'",
            "KEY='unterminated",
            "='empty'",
        ] {
            assert!(parse(value).is_err());
        }
        assert_eq!(parse("KEY='a=b'\n").unwrap()["KEY"], "a=b");
    }
    #[test]
    fn native_profile_rejects_edge_or_writable_cluster_mounts() {
        let base = serde_json::json!({"services":{"api-gw":{"image":"test"}}});
        let source = Path::new("/test").join("envoy/cds.native.yaml");
        let mut native = serde_json::json!({"services":{"api-gw":{"image":"test","volumes":[{"type":"bind","read_only":true,"target":"/etc/envoy/cds.yaml","source":source.to_str().unwrap()}]}}});
        let validate = |v: &Value| validate_native(Path::new("/test"), &base, v);
        assert!(validate(&native).is_ok());
        let mut with_functions = native.clone();
        with_functions["services"]["functions"] = serde_json::json!({});
        assert!(validate(&with_functions).is_err());
        assert!(validate(&base).is_err());
        native["services"]["api-gw"]["volumes"][0]["read_only"] = Value::Bool(false);
        assert!(validate(&native).is_err());
    }
}
