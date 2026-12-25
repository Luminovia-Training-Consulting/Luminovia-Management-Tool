//! Fixed-host read-only release evidence. No downloads or update mutations.
mod candidate {
    use super::{Result, commit, github};
    use serde_json::{Value, json};

    pub(super) async fn candidate(journal: &Value) -> Result<Value> {
        let client = github::client()?;
        let branch = github::api(&client, "/branches/main", false)
            .await?
            .ok_or("invalid_github_main_response")?;
        let sha = branch
            .pointer("/commit/sha")
            .and_then(Value::as_str)
            .ok_or("invalid_github_main_response")?;
        let sha = commit(Some(sha)).ok_or("invalid_github_main_response")?;
        let current = journal.get("currentCommit").and_then(Value::as_str);
        if current == Some(sha) {
            return Ok(json!({"status":"current","commit":sha}));
        }
        if journal.get("failedCommit").and_then(Value::as_str) == Some(sha) {
            return Ok(json!({"status":"failed_release_suppressed","commit":sha}));
        }
        release(&client, sha).await?.map_or_else(
            || Ok(json!({"status":"waiting_for_main_release","commit":sha})),
            Ok,
        )
    }

    async fn release(client: &reqwest::Client, sha: &str) -> Result<Option<Value>> {
        let tag = format!("{}{sha}", super::PREFIX);
        let path = format!("/releases/tags/{tag}");
        let Some(release) = github::api(client, &path, true).await? else {
            return Ok(None);
        };
        match release.get("draft").and_then(Value::as_bool) {
            Some(true) => return Ok(None),
            Some(false) => {}
            None => return Err("release_tag_identity_mismatch"),
        }
        if release.get("tag_name").and_then(Value::as_str) != Some(&tag) {
            return Err("release_tag_identity_mismatch");
        }
        if release.get("immutable").and_then(Value::as_bool) != Some(true) {
            return Err("automatic_release_must_be_immutable");
        }
        let tagref = format!("/git/ref/tags/{tag}");
        let object = github::api(client, &tagref, false)
            .await?
            .ok_or("release_tag_commit_mismatch")?;
        if object.pointer("/object/type").and_then(Value::as_str) != Some("commit")
            || object.pointer("/object/sha").and_then(Value::as_str) != Some(sha)
        {
            return Err("release_tag_commit_mismatch");
        }
        let prefix = format!(
            "https://github.com/{}/releases/download/{tag}/",
            github::REPOSITORY
        );
        let assets = release
            .get("assets")
            .and_then(Value::as_array)
            .ok_or("missing_or_unsafe_release_asset")?;
        let mut urls = serde_json::Map::new();
        for name in ["cms-release.tar.gz", "cms-release.json"] {
            let mut found = assets.iter().filter(|a| {
                a.get("name").and_then(Value::as_str) == Some(name)
                    && a.get("state").and_then(Value::as_str) == Some("uploaded")
            });
            let expected = format!("{prefix}{name}");
            if found
                .next()
                .and_then(|v| v.get("browser_download_url"))
                .and_then(Value::as_str)
                != Some(expected.as_str())
                || found.next().is_some()
            {
                return Err("missing_or_unsafe_release_asset");
            }
            urls.insert(name.to_owned(), json!(expected));
        }
        Ok(Some(
            json!({"status":"candidate","commit":sha,"assets":urls}),
        ))
    }
}
mod commands {
    use std::{process::Stdio, time::Duration};
    use tokio::{io::AsyncReadExt, process::Command, time::timeout};

    const MAX_OUTPUT: usize = 64 * 1024;
    const CONTAINER: &str = "luminovia-supabase-api-gw-1";
    const INSPECT_FORMAT: &str = "{{.Id}}\n{{index .Config.Labels \"com.docker.compose.project\"}}\n{{index .Config.Labels \"com.docker.compose.service\"}}\n{{.State.Status}}\n{{if .State.Health}}{{.State.Health.Status}}{{end}}";

    async fn docker(args: &[&str], duration: Duration) -> Option<(i32, Vec<u8>)> {
        let mut child = Command::new("/usr/bin/docker")
            .args(args)
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let mut stdout = child.stdout.take()?;
        let read = async move {
            let mut bytes = Vec::new();
            let mut limited = (&mut stdout).take((MAX_OUTPUT + 1) as u64);
            limited.read_to_end(&mut bytes).await.ok()?;
            (bytes.len() <= MAX_OUTPUT).then_some(bytes)
        };
        let result = timeout(duration, async {
            let (output, status) = tokio::join!(read, child.wait());
            Some((status.ok()?.code()?, output?))
        })
        .await
        .ok()??;
        Some(result)
    }

    pub(super) async fn unhealthy_gateway() -> Option<String> {
        let (code, output) = docker(
            &[
                "--host",
                "unix:///var/run/docker.sock",
                "inspect",
                "--type",
                "container",
                "--format",
                INSPECT_FORMAT,
                CONTAINER,
            ],
            Duration::from_secs(10),
        )
        .await?;
        if code != 0 {
            return None;
        }
        let text = std::str::from_utf8(&output).ok()?;
        let mut lines = text.lines();
        let id = lines.next()?;
        if lines.next()? != "luminovia-supabase"
            || lines.next()? != "api-gw"
            || lines.next()? != "running"
            || lines.next()? != "unhealthy"
            || lines.next().is_some()
        {
            return None;
        }
        (id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
        .then(|| id.to_owned())
    }

    pub(super) async fn restart(id: &str) -> bool {
        if id.len() != 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return false;
        }
        matches!(
            docker(
                &[
                    "--host",
                    "unix:///var/run/docker.sock",
                    "restart",
                    "--time",
                    "10",
                    id
                ],
                Duration::from_secs(25)
            )
            .await,
            Some((0, _))
        )
    }
}
mod decision;
mod files {
    use serde_json::Value;
    use std::{
        fs::{self, File, OpenOptions},
        io::{Read, Write},
        os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        path::Path,
    };

    const MAX: u64 = 2 * 1024 * 1024;
    const STATE: &str = "status.json";
    use super::Result;

    pub(super) fn limited(path: &Path, private: bool) -> Result<Vec<u8>> {
        load(path, private, false)?.ok_or("monitor_evidence_unavailable")
    }
    fn load(path: &Path, private: bool, missing: bool) -> Result<Option<Vec<u8>>> {
        let f = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
        {
            Ok(f) => f,
            Err(e) if missing && e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("monitor_evidence_unavailable"),
        };
        let m = f.metadata().map_err(|_| "unsafe_monitor_input")?;
        let forbidden = if private { 0o077 } else { 0o022 };
        if !m.is_file() || m.uid() != 0 || m.mode() & forbidden != 0 {
            return Err("unsafe_monitor_input");
        }
        let mut bytes = Vec::new();
        f.take(MAX + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "monitor_evidence_unavailable")?;
        if bytes.len() as u64 > MAX {
            return Err("monitor_input_too_large");
        }
        Ok(Some(bytes))
    }

    pub(super) fn read(path: &Path, missing: bool) -> Result<Value> {
        let Some(bytes) = load(path, true, missing)? else {
            return Ok(serde_json::json!({}));
        };
        let bytes = zeroize::Zeroizing::new(bytes);
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| "monitor_state_invalid")?;
        if !value.is_object() {
            return Err("monitor_state_invalid");
        }
        Ok(value)
    }

    pub(super) fn write(directory: &Path, state: &Value) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(directory)
            .map_err(|_| "monitor_evidence_unavailable")?;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| "monitor_evidence_unavailable")?;
        serde_json::to_writer(&mut tmp, state).map_err(|_| "monitor_state_invalid")?;
        tmp.write_all(b"\n")
            .map_err(|_| "monitor_evidence_unavailable")?;
        tmp.as_file()
            .sync_all()
            .map_err(|_| "monitor_evidence_unavailable")?;
        let target = directory.join(STATE);
        tmp.persist(&target)
            .map_err(|_| "monitor_evidence_unavailable")?;
        File::open(directory)
            .and_then(|f| f.sync_all())
            .map_err(|_| "monitor_evidence_unavailable")
    }

    pub(super) fn lock(path: &Path, create: bool) -> Result<Option<File>> {
        let mut attempts = 0u8;
        let f = loop {
            attempts += 1;
            let mut opts = OpenOptions::new();
            opts.read(true)
                .write(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
            if create {
                opts.create_new(true).mode(0o600);
            }
            match opts.open(path) {
                Ok(f) => break f,
                Err(e) if create && e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let mut existing = OpenOptions::new();
                    existing
                        .read(true)
                        .write(true)
                        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
                    match existing.open(path) {
                        Ok(f) => break f,
                        Err(reopen)
                            if reopen.kind() == std::io::ErrorKind::NotFound && attempts < 2 =>
                        {
                            continue;
                        }
                        Err(_) => return Err("unsafe_monitor_lock"),
                    }
                }
                Err(e) if !create && e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(_) => return Err("unsafe_monitor_lock"),
            }
        };
        let m = f.metadata().map_err(|_| "unsafe_monitor_lock")?;
        if !m.is_file() || m.uid() != 0 || m.mode() & 0o022 != 0 || m.nlink() != 1 {
            return Err("unsafe_monitor_lock");
        }
        match f.try_lock() {
            Ok(()) => Ok(Some(f)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(_) => Err("unsafe_monitor_lock"),
        }
    }

    pub(super) fn prepare(directory: &Path, create: bool) -> Result<()> {
        let invalid = "unsafe_monitor_directory";
        let (caller, _) = tokio::net::UnixStream::pair().map_err(|_| invalid)?;
        if caller.peer_cred().map_err(|_| invalid)?.uid() != 0 {
            return Err(invalid);
        }
        for path in [directory.parent().ok_or(invalid)?, directory] {
            if create && path == directory {
                match fs::DirBuilder::new().mode(0o700).create(path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(_) => return Err(invalid),
                }
            }
            let m = fs::symlink_metadata(path).map_err(|_| invalid)?;
            if !m.is_dir() || m.uid() != 0 || m.mode() & 0o077 != 0 {
                return Err(invalid);
            }
        }
        Ok(())
    }
}
mod github {
    use super::{PREFIX, Result, commit};
    use serde_json::Value;
    use std::time::Duration;

    pub(super) const REPOSITORY: &str = "Luminovia-Training-Consulting/Luminovia-Management-Tool";
    const MAX_BYTES: usize = 2 * 1024 * 1024;

    pub(super) fn client() -> Result<reqwest::Client> {
        reqwest::Client::builder()
            .no_proxy()
            .retry(reqwest::retry::never())
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| "github_request_failed")
    }

    pub(super) async fn api(
        client: &reqwest::Client,
        path: &str,
        missing_ok: bool,
    ) -> Result<Option<Value>> {
        let route = if missing_ok {
            "/releases/tags/"
        } else {
            "/git/ref/tags/"
        };
        let tag = path
            .strip_prefix(route)
            .and_then(|tag| tag.strip_prefix(PREFIX));
        if commit(tag).is_none() && (missing_ok || path != "/branches/main") {
            return Err("github_request_failed");
        }
        let url = format!("https://api.github.com/repos/{REPOSITORY}{path}");
        let mut response = client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header(
                reqwest::header::USER_AGENT,
                "Luminovia-Development-Updater/1",
            )
            .header("X-GitHub-Api-Version", "2026-03-10")
            .send()
            .await
            .map_err(|_| "github_request_failed")?;
        if missing_ok && response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if response.status() != reqwest::StatusCode::OK {
            return Err("github_request_failed");
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "github_request_failed")?
        {
            if body
                .len()
                .checked_add(chunk.len())
                .is_none_or(|size| size > MAX_BYTES)
            {
                return Err("github_response_too_large");
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body)
            .map(Some)
            .map_err(|_| "github_request_failed")
    }
}
mod health {
    use super::super::health_policy::{JWKS_LIMIT, REST_LIMIT, internal_rest_ready, public_jwks};
    use serde_json::{Value, json};
    use std::path::Path;
    use std::time::Duration;

    const ORIGIN: &str = "https://cms.luminovia.org";
    const MAX_BYTES: usize = 2 * 1024 * 1024;

    fn client() -> Option<reqwest::Client> {
        reqwest::Client::builder()
            .no_proxy()
            .retry(reqwest::retry::never())
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .timeout(Duration::from_secs(8))
            .build()
            .ok()
    }

    async fn probe(
        client: &reqwest::Client,
        path: &str,
        key: Option<&str>,
        limit: usize,
    ) -> Option<Vec<u8>> {
        let url = format!("{ORIGIN}{path}");
        let mut request = client
            .get(url)
            .header("Cache-Control", "no-cache")
            .header("User-Agent", "Luminovia-Deployment-Monitor/1");
        if let Some(key) = key {
            request = request.header("apikey", key);
        }
        let mut response = request.send().await.ok()?;
        if response.status() != reqwest::StatusCode::OK {
            return None;
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if body.len().checked_add(chunk.len())? > limit {
                return None;
            }
            body.extend_from_slice(&chunk);
        }
        Some(body)
    }

    fn publishable(root: &Path) -> Option<String> {
        let bytes = zeroize::Zeroizing::new(
            super::files::limited(&root.join("private/selfhost.env"), true).ok()?,
        );
        let text = std::str::from_utf8(&bytes).ok()?;
        let mut matches = text
            .lines()
            .filter_map(|line| line.strip_prefix("SUPABASE_PUBLISHABLE_KEY="));
        let value = matches.next()?.trim().trim_matches(['"', '\'']);
        if matches.next().is_some()
            || !value.strip_prefix("sb_publishable_").is_some_and(|tail| {
                !tail.is_empty()
                    && tail
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
        {
            return None;
        }
        Some(value.to_owned())
    }

    pub(super) async fn health(root: &Path, installed: Option<&str>) -> Value {
        let Some(client) = client() else {
            return json!({"frontend":"unverified", "auth":"unverified","rest":"unverified"});
        };
        let key = publishable(root);
        let (body, auth, rest) = match key.as_deref() {
            Some(key) => {
                let (body, auth, jwks, capabilities) = tokio::join!(
                    probe(&client, "", None, MAX_BYTES),
                    probe(&client, "/backend/auth/v1/health", Some(key), MAX_BYTES),
                    probe(
                        &client,
                        "/backend/auth/v1/.well-known/jwks.json",
                        Some(key),
                        JWKS_LIMIT
                    ),
                    probe(
                        &client,
                        "/backend/rest/v1/rpc/installation_capabilities",
                        Some(key),
                        REST_LIMIT
                    ),
                );
                (
                    body,
                    if auth.is_some() && jwks.as_deref().is_some_and(public_jwks) {
                        "ok"
                    } else {
                        "unreachable"
                    },
                    if capabilities.as_deref().is_some_and(internal_rest_ready) {
                        "ok"
                    } else {
                        "unreachable"
                    },
                )
            }
            None => (
                probe(&client, "", None, MAX_BYTES).await,
                "unverified",
                "unverified",
            ),
        };
        let mut frontend = if body.is_some() {
            "unverified"
        } else {
            "unreachable"
        };
        if let (Some(body), Some(installed)) = (body.as_ref(), installed) {
            let expected = root.join("www/releases").join(installed).join("index.html");
            if let Ok(bytes) = super::files::limited(&expected, false) {
                frontend = if !bytes.is_empty() && bytes == *body {
                    "ok"
                } else {
                    "drift"
                };
            }
        }

        json!({"frontend":frontend,"auth":auth,"rest":rest})
    }
}
mod installed {
    //! Read a single updater snapshot under the same advisory lock as the writer.
    //! Drop the lock before running any HTTPS probes.
    use super::{PREFIX, Result, commit};
    use serde_json::{Value, json};
    use std::{
        fs::{self, File, OpenOptions},
        io::{ErrorKind, Read},
        os::unix::fs::{MetadataExt, OpenOptionsExt},
        path::Path,
    };
    const MAX_STATE: u64 = 4 * 1024 * 1024;
    const PRIVATE: &str = "installation_evidence_not_private";
    const ABSENT: &str = "installation_not_initialized";
    const INVALID: &str = "installation_state_invalid";

    fn evidence_error(err: std::io::Error) -> &'static str {
        if err.kind() == ErrorKind::NotFound {
            ABSENT
        } else {
            PRIVATE
        }
    }

    fn private_file(path: &Path) -> Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .map_err(evidence_error)?;
        let m = file.metadata().map_err(|_| PRIVATE)?;
        if !m.is_file() || m.uid() != 0 || m.mode() & 0o077 != 0 || m.nlink() != 1 {
            return Err(PRIVATE);
        }
        Ok(file)
    }

    pub(super) fn snapshot(root: &Path) -> Result<(Value, Result<Value>)> {
        let private = root.join("private");
        let control = private.join("updates");
        for path in [&private, &control] {
            let m = fs::symlink_metadata(path).map_err(evidence_error)?;
            if !m.is_dir() || m.uid() != 0 || m.mode() & 0o077 != 0 {
                return Err(PRIVATE);
            }
        }
        let lock = private_file(&control.join("updater.lock"))?;
        match lock.try_lock_shared() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Err("installation_update_running"),
            Err(_) => return Err(PRIVATE),
        }
        let mut raw = zeroize::Zeroizing::new(Vec::new());
        private_file(&control.join("state.json"))?
            .take(MAX_STATE + 1)
            .read_to_end(&mut raw)
            .map_err(|_| INVALID)?;
        if raw.len() as u64 > MAX_STATE {
            return Err(INVALID);
        }
        let state: Value = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
        if !state.is_object() {
            return Err(INVALID);
        }
        let result = verify(&root.join("www"), &state);
        Ok((state, result))
    }

    fn verify(www: &Path, state: &Value) -> Result<Value> {
        if state["manualRecoveryRequired"] == true {
            return Err("installation_recovery_required");
        }
        if !matches!(fs::symlink_metadata(www.join("maintenance.enabled")),Err(e) if e.kind()==ErrorKind::NotFound)
        {
            return Err("installation_maintenance_active");
        }
        if state["currentCommit"].is_null() {
            return Err(ABSENT);
        }
        let current = commit(state["currentCommit"].as_str()).ok_or(INVALID)?;
        let mismatch = "installation_release_mismatch";
        let target = fs::read_link(www.join("current")).map_err(|_| mismatch)?;
        // Path equality normalizes redundant separators. Compare the literal link.
        if target.as_os_str() != std::ffi::OsStr::new(&format!("releases/{current}")) {
            return Err(mismatch);
        }
        let releases = www.join("releases");
        let release = releases.join(current);
        let missing = "installation_release_missing";
        for path in [www, &releases, &release] {
            if !fs::symlink_metadata(path).map_err(|_| missing)?.is_dir() {
                return Err(missing);
            }
        }
        let index = fs::symlink_metadata(release.join("index.html")).map_err(|_| missing)?;
        if !index.is_file() || index.len() == 0 {
            return Err(missing);
        }
        Ok(json!({"status":"installed","version":format!("{PREFIX}{current}"),"commit":current}))
    }
}
mod notify;
mod recovery {
    use super::{ROOT, Result};
    use jiff::{SignedDuration, Timestamp};
    use serde_json::{Value, json};
    use std::{fs, path::Path};

    const LOCK: &str = "/run/lock/luminovia-maintenance.lock";
    const REBOOT_PENDING: &str = "/run/luminovia-reboot-pending";
    const COOLDOWN: SignedDuration = SignedDuration::from_hours(6);

    pub(super) fn fenced(root: &Path, journal: &Value) -> bool {
        [root.join("www/maintenance.enabled"), REBOOT_PENDING.into()].iter().any(|path|
        !matches!(fs::symlink_metadata(path),Err(e) if e.kind()==std::io::ErrorKind::NotFound))
        || journal.get("manualRecoveryRequired") == Some(&Value::Bool(true))
    }

    fn str_at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
        let mut at = v;
        for key in path {
            at = at.get(*key)?;
        }
        at.as_str()
    }

    pub(super) async fn recover(
        root: &Path,
        directory: &Path,
        state: &mut Value,
        now: Timestamp,
    ) -> Result<()> {
        if root != Path::new(ROOT)
            || state.get("installedCommit").is_none_or(Value::is_null)
            || !matches!(
                state.get("status").and_then(Value::as_str),
                Some("current" | "waiting_for_install" | "waiting_for_release")
            )
            || !auth_gateway_unreachable(state.get("health").unwrap_or(&Value::Null))
        {
            return Ok(());
        }

        let incident = format!(
            "{}:{}",
            str_at(state, &["incident", "key"]).ok_or("monitor_state_invalid")?,
            str_at(state, &["incident", "firstSeen"]).ok_or("monitor_state_invalid")?
        );
        let previous = state.pointer("/lastRecovery/api-gw");
        if let Some(previous) = previous.filter(|v| !v.is_null()) {
            if previous.get("incident").and_then(Value::as_str) == Some(&incident) {
                return Ok(());
            }
            if let Some(at) = previous.get("at").and_then(Value::as_str) {
                let at = at
                    .parse::<Timestamp>()
                    .map_err(|_| "monitor_state_invalid")?;
                if now - at < COOLDOWN {
                    return Ok(());
                }
            } else {
                return Err("monitor_state_invalid");
            }
        }

        let Some(_lock) = super::files::lock(Path::new(LOCK), true)? else {
            return Ok(());
        };
        let Ok((journal, Ok(current))) = super::installed::snapshot(root) else {
            return Ok(());
        };
        if fenced(root, &journal) {
            return Ok(());
        }
        if current.get("status").and_then(Value::as_str) != Some("installed")
            || current.get("commit") != state.get("installedCommit")
        {
            return Ok(());
        }
        let current_health =
            super::health::health(root, state.get("installedCommit").and_then(Value::as_str)).await;
        if !auth_gateway_unreachable(&current_health) {
            return Ok(());
        }
        let Some(target) = super::commands::unhealthy_gateway().await else {
            return Ok(());
        };

        // A reboot fence can appear while the updater or HTTPS checks run.
        let Ok((latest, Ok(release))) = super::installed::snapshot(root) else {
            return Ok(());
        };
        if fenced(root, &latest) || release != current || latest != journal {
            return Ok(());
        }
        state["lastRecovery"]["api-gw"] = json!({
            "at": now.to_string(), "incident": incident, "result": "requested"
        });
        super::files::write(directory, state)?;
        if !super::commands::restart(&target).await {
            state["lastRecovery"]["api-gw"]["result"] = json!("restart_failed");
            super::files::write(directory, state)?;
        }
        Ok(())
    }

    fn auth_gateway_unreachable(checks: &Value) -> bool {
        checks.get("frontend").and_then(Value::as_str) == Some("ok")
            && checks.get("auth").and_then(Value::as_str) == Some("unreachable")
    }
}
pub(crate) mod unit {
    //! Inspect systemd's effective command, including overrides, before retiring
    //! the Python launcher. Never execute or echo the observed command line.
    use std::io::{self, Read};

    const LIMIT: u64 = 16 * 1024;
    const INVALID: &str = "native monitor unit review required";
    const BINARY: &str = "/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance";

    fn approved(input: &str) -> bool {
        let (mut load, mut reload, mut command) = (None, None, None);
        for line in input.lines() {
            let Some((key, value)) = line.split_once('=') else {
                return false;
            };
            let slot = match key {
                "LoadState" => &mut load,
                "NeedDaemonReload" => &mut reload,
                "ExecStart" => &mut command,
                _ => return false,
            };
            if slot.replace(value).is_some() {
                return false;
            }
        }
        if reload != Some("no") {
            return false;
        }
        match (load, command) {
            (Some("not-found" | "masked"), Some("")) => true,
            (Some("loaded"), Some(value)) => {
                // A oneshot service may have several commands. Reject an appended
                // command even if the first one names the expected native binary.
                let Some(body) = value.strip_prefix("{ ").and_then(|v| v.strip_suffix(" }")) else {
                    return false;
                };
                if body.contains(['{', '}']) {
                    return false;
                }
                let mut fields = body.split(" ; ");
                let Some(path) = fields.next().and_then(|s| s.strip_prefix("path=")) else {
                    return false;
                };
                let Some(argv) = fields.next().and_then(|s| s.strip_prefix("argv[]=")) else {
                    return false;
                };
                path == BINARY
                    && matches!(
                        argv.strip_prefix(BINARY),
                        Some(
                            " --deployment-monitor --once"
                                | " --deployment-monitor --once --recover-stateless"
                        )
                    )
                    && !fields.any(|s| s.starts_with("argv[]=") || s.starts_with("path="))
            }
            _ => false,
        }
    }

    pub(crate) fn verify() -> super::Result<()> {
        let mut input = String::new();
        io::stdin()
            .lock()
            .take(LIMIT + 1)
            .read_to_string(&mut input)
            .map_err(|_| INVALID)?;
        if input.len() as u64 > LIMIT || !approved(&input) {
            return Err(INVALID);
        }
        println!("native-monitor-unit-v1");
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn only_a_single_effective_monitor_command_is_accepted() {
            let start = format!(
                "{{ path={BINARY} ; argv[]={BINARY} --deployment-monitor --once ; ignore_errors=no ; pid=0 }}"
            );
            let facts = format!("LoadState=loaded\nExecStart={start}\nNeedDaemonReload=no\n");
            assert!(approved(&facts));
            assert!(approved(
                &facts.replace("--once", "--once --recover-stateless")
            ));
            for bad in [
                facts.replace(BINARY, "/usr/bin/python3"),
                facts.replace("--once", "--status"),
                facts.replace("--once", "--once --extra"),
                facts.replace("Reload=no", "Reload=yes"),
                facts.replace(&start, &format!("{start} ; {start}")),
                format!("{facts}ExecStart="),
                facts.replace("LoadState=loaded", "LoadState=error"),
            ] {
                assert!(!approved(&bad));
            }
        }
        #[test]
        fn no_unit_requires_explicit_evidence() {
            assert!(!approved(""));
            for state in ["not-found", "masked"] {
                let facts = format!("NeedDaemonReload=no\nLoadState={state}\nExecStart=");
                assert!(approved(&facts));
                assert!(!approved(&(facts + "python3")));
            }
        }
    }
}
use jiff::Timestamp;
use serde_json::{Value, json};
use std::{ffi::OsString, path::Path};
const PREFIX: &str = "cms-dev-";
const ROOT: &str = "/opt/luminovia-portal";
type Result<T> = std::result::Result<T, &'static str>;

fn commit(value: Option<&str>) -> Option<&str> {
    value.filter(|v| {
        v.len() == 40
            && v.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

async fn execute(args: &[OsString]) -> Result<Value> {
    let (status, recover) = match args {
        [mode] if mode == "--status" => (true, false),
        [mode] if mode == "--once" => (false, false),
        [mode, flag] if mode == "--once" && flag == "--recover-stateless" => (false, true),
        _ => return Err("invalid_monitor_arguments"),
    };
    let root = Path::new(ROOT);
    let directory = root.join("private/deployment-monitor");
    files::prepare(&directory, !status)?;
    let path = directory.join("status.json");
    if status {
        return files::read(&path, false);
    }
    let Some(_guard) = files::lock(&directory.join("monitor.lock"), true)? else {
        return Ok(json!({"status":"monitor_busy"}));
    };
    let previous = files::read(&path, true)?;
    let snapshot = installed::snapshot(root);
    let absent = json!({});
    let (journal, local) = match &snapshot {
        Ok((journal, local)) => (journal, local.clone()),
        Err("installation_update_running") => return Ok(json!({"status":"maintenance"})),
        Err(code) => (&absent, Err(*code)),
    };
    let fenced = recovery::fenced(root, journal);
    let installed = local.unwrap_or_else(|code| json!({"status":"unavailable","failureCode":code}));
    let (candidate, checks) = if fenced {
        (json!({}), Value::Null)
    } else {
        let sha = commit(installed["commit"].as_str());
        let (candidate, checks) =
            tokio::join!(candidate::candidate(journal), health::health(root, sha));
        // A deployment may have started while the external probes were in
        // flight. Preserve the previous incident rather than acting on mixed evidence.
        if recovery::fenced(root, journal) || installed::snapshot(root) != snapshot {
            return Ok(json!({"status":"maintenance"}));
        }
        (
            candidate.unwrap_or_else(|code| json!({"status":"unavailable","failureCode":code})),
            checks,
        )
    };
    let now = Timestamp::now();
    let mut state = decision::observe(
        &previous, journal, &installed, &candidate, checks, fenced, now,
    )?;
    if recover
        && state["incident"]["kind"] == "auth_unreachable"
        && state["incident"]["count"].as_u64().unwrap_or(0) >= 2
    {
        recovery::recover(root, &directory, &mut state, now).await?;
    }
    if decision::alert(&state, now)? && state["incident"]["notification"].is_null() {
        // A crash during SMTP must not cause another delivery attempt.
        state["incident"]["notification"] = json!("claimed");
        files::write(&directory, &state)?;
        let delivery = notify::notify(&directory, &state).await;
        state["incident"]["notification"] = json!(delivery);
        eprintln!(
            "{}",
            json!({"event":"deployment_alert","incident":state["incident"]["kind"],"delivery":delivery})
        );
    }
    files::write(&directory, &state)?;
    Ok(state)
}

pub(crate) async fn run(args: &[OsString]) -> Result<()> {
    print_result(execute(args).await)
}

pub(crate) async fn release_status(args: &[OsString]) -> Result<()> {
    let root = Path::new(ROOT);
    let result = match args {
        [mode] if mode == "--installed" => {
            installed::snapshot(root).and_then(|(_, release)| release)
        }
        [mode] if mode == "--check" => {
            let before = installed::snapshot(root);
            let result = match &before {
                Ok((journal, _)) => candidate::candidate(journal).await,
                Err("installation_not_initialized") => candidate::candidate(&json!({})).await,
                Err(code) => Err(*code),
            };
            if installed::snapshot(root) != before {
                Err("installation_update_running")
            } else {
                result
            }
        }
        _ => Err("invalid_release_status_arguments"),
    };
    print_result(result)
}

fn print_result(result: Result<Value>) -> Result<()> {
    match result {
        Ok(value) => {
            println!("{value}");
            Ok(())
        }
        Err(code) => {
            println!("{}", json!({"status":"failed","failureCode":code}));
            Err(code)
        }
    }
}
