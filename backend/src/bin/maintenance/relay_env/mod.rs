//! Standalone relay setup. Never print private environment contents.
#[cfg(unix)]
pub(crate) mod files {
    use super::plan::{parse, plan};
    use std::{
        fs::{self, OpenOptions},
        io::{Read, Write},
        os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        path::Path,
    };

    const BAD: &str = "invalid mail relay environment";
    const MAX: u64 = 1024 * 1024;

    fn effective_uid() -> Result<u32, &'static str> {
        fs::read_to_string("/proc/self/status")
            .map_err(|_| BAD)?
            .lines()
            .find_map(|line| line.strip_prefix("Uid:"))
            .and_then(|ids| ids.split_ascii_whitespace().nth(1))
            .and_then(|uid| uid.parse().ok())
            .ok_or(BAD)
    }

    fn inspect(path: &Path, directory: bool) -> Result<fs::Metadata, &'static str> {
        if !path.is_absolute() {
            return Err(BAD);
        }
        let meta = fs::symlink_metadata(path).map_err(|_| BAD)?;
        if meta.file_type().is_symlink()
            || (directory && !meta.is_dir())
            || (!directory && !meta.is_file())
            || (!directory && meta.nlink() != 1)
            || meta.uid() != effective_uid()?
            || meta.permissions().mode() & 0o077 != 0
        {
            return Err(BAD);
        }
        Ok(meta)
    }
    fn read_checked(path: &Path, expected: &fs::Metadata) -> Result<String, &'static str> {
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(path)
            .map_err(|_| BAD)?;
        let opened = f.metadata().map_err(|_| BAD)?;
        if !opened.is_file()
            || opened.dev() != expected.dev()
            || opened.ino() != expected.ino()
            || opened.len() != expected.len()
            || opened.len() > MAX
        {
            return Err(BAD);
        }
        let mut bytes = Vec::with_capacity(opened.len() as usize);
        f.take(MAX + 1).read_to_end(&mut bytes).map_err(|_| BAD)?;
        let after = inspect(path, false)?;
        if bytes.len() as u64 != opened.len()
            || after.dev() != opened.dev()
            || after.ino() != opened.ino()
        {
            return Err(BAD);
        }
        String::from_utf8(bytes).map_err(|_| BAD)
    }
    pub(crate) fn exclusive(path: &Path, contents: &str) -> Result<(), &'static str> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)
            .map_err(|_| BAD)?;
        if file
            .set_permissions(fs::Permissions::from_mode(0o600))
            .and_then(|_| file.write_all(contents.as_bytes()))
            .and_then(|_| file.sync_all())
            .is_err()
        {
            let _ = fs::remove_file(path);
            return Err("cannot persist relay configuration");
        }
        Ok(())
    }

    pub(crate) fn locked_directory(
        parent: &Path,
    ) -> Result<(fs::File, std::path::PathBuf), &'static str> {
        if !parent.is_absolute() || fs::canonicalize(parent).map_err(|_| BAD)? != parent {
            return Err(BAD);
        }
        let expected = inspect(parent, true)?;
        if expected.permissions().mode() & 0o777 != 0o700 {
            return Err(BAD);
        }
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW)
            .open(parent)
            .map_err(|_| BAD)?;
        dir.try_lock().map_err(|_| "private directory busy")?;
        let opened = dir.metadata().map_err(|_| BAD)?;
        if opened.dev() != expected.dev() || opened.ino() != expected.ino() {
            return Err(BAD);
        }
        use std::os::fd::AsRawFd;
        let base = std::path::PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()));
        Ok((dir, base))
    }

    pub(super) fn migrate(path: &Path, apply: bool) -> Result<bool, &'static str> {
        if apply && effective_uid()? != 0 {
            return Err("apply mail relay migration as root");
        }
        let parent = path.parent().ok_or(BAD)?;
        let (dir, base) = locked_directory(parent)?;
        // Resolve every subsequent operation relative to this locked directory.
        let name = path.file_name().ok_or(BAD)?;
        let path = base.join(name);
        let mut worker_name = name.to_owned();
        worker_name.push(".notification.env");
        let worker = base.join(worker_name);
        let before = inspect(&path, false)?;
        let original = read_checked(&path, &before)?;
        let p = plan(&original)?;
        let missing = match fs::symlink_metadata(&worker) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(_) => return Err(BAD),
            Ok(_) => {
                let settings = parse(&read_checked(&worker, &inspect(&worker, false)?)?)?;
                for (key, value) in parse(&p.notification)? {
                    if key != "PORTAL_NOTIFICATION_MAIL_ENABLED"
                        && settings.get(&key) != Some(&value)
                    {
                        return Err("existing notification settings conflict with relay");
                    }
                }
                false
            }
        };
        let changed = p.server != original;
        if !apply || (!changed && !missing) {
            return Ok(changed || missing);
        }
        let tmp = base.join(format!(
            ".relay-{:032x}.tmp",
            getrandom::u64().map_err(|_| BAD)?
        ));
        if changed {
            exclusive(&tmp, &p.server)?;
        }
        let mut created = false;
        let outcome = (|| {
            if missing {
                exclusive(&worker, &p.notification)?;
                created = true;
                dir.sync_all().map_err(|_| BAD)?;
            }
            if read_checked(&path, &before)? != original {
                return Err(BAD);
            }
            if changed {
                fs::rename(&tmp, &path).map_err(|_| BAD)?;
            }
            Ok(())
        })();
        if let Err(err) = outcome {
            if changed {
                let _ = fs::remove_file(&tmp);
            }
            if created {
                let _ = fs::remove_file(&worker);
            }
            if let Err(sync_err) = dir.sync_all() {
                eprintln!("failed to sync relay config directory during rollback: {sync_err}");
            }
            return Err(err);
        }
        dir.sync_all()
            .map_err(|_| "relay settings written but directory sync failed")?;
        Ok(true)
    }
}
pub(crate) mod plan {
    #[cfg(unix)]
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    #[cfg(unix)]
    use luminovia_backend::hex::encode_lower;
    use reqwest::Url;

    #[cfg(unix)]
    pub(super) struct Plan {
        pub(super) server: String,
        pub(super) notification: String,
    }

    pub(crate) fn parse(
        original: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, &'static str> {
        if original.is_empty() || original.len() > 1024 * 1024 {
            return Err("invalid environment size");
        }
        let mut values = std::collections::BTreeMap::<String, String>::new();
        for line in original.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, rest) = line.split_once("='").ok_or("invalid environment entry")?;
            if !key.starts_with(|c: char| c.is_ascii_uppercase())
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                || !rest.ends_with('\'')
            {
                return Err("invalid environment entry");
            }
            let value = &rest[..rest.len() - 1];
            if value.contains(['\'', '\r', '\n', '\0'])
                || values.insert(key.to_owned(), value.to_owned()).is_some()
            {
                return Err("invalid environment entry");
            }
        }
        Ok(values)
    }
    #[cfg(unix)]
    pub(super) fn plan(original: &str) -> Result<Plan, &'static str> {
        let values = parse(original)?;
        for key in ["SERVICE_ROLE_KEY", "SUPABASE_PUBLIC_URL", "SITE_URL"] {
            if values.get(key).is_none_or(String::is_empty) {
                return Err("required environment missing");
            }
        }
        let keys = [
            "MAIL_RELAY_USERNAME",
            "MAIL_RELAY_PASSWORD",
            "PORTAL_MAIL_RELAY_CONTROL_TOKEN",
        ];
        let count = keys
            .iter()
            .filter(|k| values.get(**k).is_some_and(|v| !v.is_empty()))
            .count();
        if count != 0 && count != keys.len() {
            return Err("incomplete relay settings");
        }
        let (username, password, token);
        if count == 3 {
            username = values[keys[0]].clone();
            password = values[keys[1]].clone();
            token = values[keys[2]].clone();
        } else {
            let mut a = [0u8; 12];
            let mut b = [0u8; 32];
            let mut c = [0u8; 32];
            getrandom::fill(&mut a).map_err(|_| "credential generation failed")?;
            getrandom::fill(&mut b).map_err(|_| "credential generation failed")?;
            getrandom::fill(&mut c).map_err(|_| "credential generation failed")?;
            username = format!("relay-{}@internal.invalid", encode_lower(&a));
            password = URL_SAFE_NO_PAD.encode(b);
            token = URL_SAFE_NO_PAD.encode(c);
        }
        if !valid_user(&username) || password.len() < 40 || token.len() < 40 {
            return Err("invalid relay settings");
        }

        let capture = values
            .get("PORTAL_MAIL_RELAY_CAPTURE_PENDING")
            .cloned()
            .unwrap_or_else(|| {
                (values["SITE_URL"] == "https://cms.luminovia.org"
                    && values.get("SMTP_HOST").is_some_and(|s| s == "mailpit"))
                .to_string()
            });
        let additions = [
            ("MAIL_RELAY_USERNAME", username.as_str()),
            ("MAIL_RELAY_PASSWORD", password.as_str()),
            ("PORTAL_MAIL_RELAY_CONTROL_TOKEN", token.as_str()),
            ("PORTAL_MAIL_RELAY_CAPTURE_PENDING", capture.as_str()),
            ("PORTAL_AUTH_SMTP_HOST", "mail-relay"),
            ("PORTAL_AUTH_SMTP_PORT", "2525"),
            ("PORTAL_AUTH_SMTP_USER", username.as_str()),
            ("PORTAL_AUTH_SMTP_PASS", password.as_str()),
            ("PORTAL_MAIL_RELAY_URL", "http://mail-relay:8080"),
            (
                "SMTP_ADMIN_EMAIL",
                values
                    .get("SMTP_ADMIN_EMAIL")
                    .filter(|s| !s.is_empty())
                    .map(String::as_str)
                    .unwrap_or("no-reply@example.invalid"),
            ),
        ];
        let mut server = String::with_capacity(original.len());
        let newline = if original.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        for line in original.split_inclusive('\n') {
            let key = line.split_once('=').map(|(k, _)| k);
            if let Some((k, v)) = additions
                .iter()
                .copied()
                .find(|(k, v)| Some(*k) == key && values.get(*k).is_some_and(|old| old != v))
            {
                server.push_str(&format!("{k}='{v}'{newline}"));
            } else {
                server.push_str(line);
            }
        }
        for (k, v) in additions {
            if !values.contains_key(k) {
                if !server.ends_with('\n') {
                    server.push_str(newline);
                }
                server.push_str(&format!("{k}='{v}'{newline}"));
            }
        }
        if server.len() > 1024 * 1024 {
            return Err("updated environment too large");
        }
        let rendered = parse(&server)?;
        let notification = notification(&rendered)?;
        Ok(Plan {
            server,
            notification,
        })
    }

    pub(crate) fn notification(
        values: &std::collections::BTreeMap<String, String>,
    ) -> Result<String, &'static str> {
        for key in [
            "SERVICE_ROLE_KEY",
            "SUPABASE_PUBLIC_URL",
            "SITE_URL",
            "MAIL_RELAY_USERNAME",
            "MAIL_RELAY_PASSWORD",
        ] {
            if values.get(key).is_none_or(String::is_empty) {
                return Err("required notification environment missing");
            }
        }
        let username = &values["MAIL_RELAY_USERNAME"];
        let password = &values["MAIL_RELAY_PASSWORD"];
        if !valid_user(username) || password.len() < 40 {
            return Err("invalid relay settings");
        }
        let public = secure(&values["SUPABASE_PUBLIC_URL"], false)?;
        let app = secure(&values["SITE_URL"], true)?;
        let notification = [
            ("PORTAL_NOTIFICATION_MAIL_ENABLED", "false"),
            ("PORTAL_NOTIFICATION_API_URL", public.as_str()),
            ("PORTAL_NOTIFICATION_APP_ORIGIN", app.as_str()),
            (
                "PORTAL_NOTIFICATION_SERVICE_KEY",
                values["SERVICE_ROLE_KEY"].as_str(),
            ),
            ("PORTAL_NOTIFICATION_SMTP_USERNAME", username.as_str()),
            ("PORTAL_NOTIFICATION_SMTP_PASSWORD", password.as_str()),
            ("PORTAL_NOTIFICATION_SMTP_PORT", "2526"),
            ("PORTAL_NOTIFICATION_BATCH", "10"),
            ("PORTAL_NOTIFICATION_TIMEOUT_SECONDS", "15"),
        ];
        let notification: String = notification
            .into_iter()
            .map(|(k, v)| format!("{k}='{v}'\n"))
            .collect();
        parse(&notification)?;
        Ok(notification)
    }
    fn valid_user(s: &str) -> bool {
        let Some(hex) = s
            .strip_prefix("relay-")
            .and_then(|s| s.strip_suffix("@internal.invalid"))
        else {
            return false;
        };
        hex.len() == 24
            && hex
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }
    fn secure(s: &str, root: bool) -> Result<String, &'static str> {
        let u = Url::parse(s).map_err(|_| "invalid public URL")?;
        if u.scheme() != "https"
            || !u.username().is_empty()
            || u.password().is_some()
            || u.query().is_some()
            || u.fragment().is_some()
            || u.path().contains("..")
            || (root && u.path() != "/")
        {
            return Err("invalid public URL");
        }
        Ok(u.as_str().trim_end_matches('/').to_owned())
    }
}
pub(crate) use plan::notification;

#[cfg(unix)]
pub(crate) fn run(path: &std::path::Path, apply: bool) -> Result<(), &'static str> {
    let changed = files::migrate(path, apply)?;
    println!(
        "{}",
        match (changed, apply) {
            (false, _) => "Relay settings already configured.",
            (true, false) => "Relay setup required. No changes made.",
            (true, true) => "Relay settings updated. Mail delivery settings preserved.",
        }
    );
    Ok(())
}
