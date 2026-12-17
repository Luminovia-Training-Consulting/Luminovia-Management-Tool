//! Read-only Linux installed-release evidence probe. The probe walks trusted
//! installation directories using held file descriptors and Linux procfs. It
//! confirms type, ownership and mode through an O_PATH handle before opening
//! private evidence for reading. The shared nonblocking lock coordinates the
//! snapshot with the updater and other writers that honor its advisory lock.

#[cfg(target_os = "linux")]
#[path = "../common/delivery_inputs.rs"]
mod delivery_inputs;
#[cfg(target_os = "linux")]
#[path = "../common/edge_inputs.rs"]
mod edge_inputs;
#[cfg(target_os = "linux")]
#[path = "../common/native_inputs.rs"]
mod native_inputs;
#[cfg(target_os = "linux")]
#[path = "../common/retired_inputs.rs"]
mod retired_inputs;
#[cfg(target_os = "linux")]
mod linux {
    use super::native_inputs;
    use serde_json::Value;
    use std::fs::{self, File, Metadata, OpenOptions, TryLockError};
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::path::{Component, Path, PathBuf};

    const MAX_STATE: u64 = 4 * 1024 * 1024;
    type Result<T> = std::result::Result<T, &'static str>;

    fn error(error: &std::io::Error, missing: &'static str) -> &'static str {
        if error.kind() == std::io::ErrorKind::NotFound {
            missing
        } else {
            "installation_evidence_unavailable"
        }
    }
    fn fd_path(fd: &File, name: &str) -> PathBuf {
        PathBuf::from(format!(
            "/proc/self/fd/{}/{name}",
            std::os::fd::AsRawFd::as_raw_fd(fd)
        ))
    }
    fn open_dir(parent: &File, name: &str, missing: &'static str) -> Result<File> {
        let path = fd_path(parent, name);
        let pinned = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(path)
            .map_err(|e| error(&e, missing))?;
        if !pinned
            .metadata()
            .map_err(|_| "installation_evidence_unavailable")?
            .is_dir()
        {
            return Err(missing);
        }
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY)
            .open(format!(
                "/proc/self/fd/{}",
                std::os::fd::AsRawFd::as_raw_fd(&pinned)
            ))
            .map_err(|_| "installation_evidence_unavailable")
    }
    fn metadata_at(parent: &File, name: &str) -> Result<Metadata> {
        entry_metadata(parent, name).map_err(|e| error(&e, "installation_release_missing"))
    }
    fn entry_metadata(parent: &File, name: &str) -> std::io::Result<Metadata> {
        // `symlink_metadata` performs lstat on the final entry while the parent
        // remains anchored by its held descriptor. This also handles symlink
        // metadata consistently on the deployed Linux musl runtime.
        fs::symlink_metadata(fd_path(parent, name))
    }
    fn private_file(parent: &File, name: &str, uid: u32, missing: &'static str) -> Result<File> {
        let path = fd_path(parent, name);
        let handle = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|e| error(&e, missing))?;
        let meta = handle
            .metadata()
            .map_err(|_| "installation_evidence_unavailable")?;
        if meta.file_type().is_symlink() {
            return Err("installation_evidence_unavailable");
        }
        if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
            return Err("installation_evidence_not_private");
        }
        // Reopening the pinned object through procfs avoids re-resolving its name.
        // O_NONBLOCK makes this safe even if a hostile concurrent rename changes
        // the name after inspection; the opened inode is still the inspected one.
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(format!(
                "/proc/self/fd/{}",
                std::os::fd::AsRawFd::as_raw_fd(&handle)
            ))
            .map_err(|_| "installation_evidence_unavailable")
    }
    fn parse_euid() -> Result<u32> {
        let status = fs::read_to_string("/proc/self/status")
            .map_err(|_| "installation_evidence_unavailable")?;
        let mut lines = status.lines().filter(|line| line.starts_with("Uid:"));
        let line = lines.next().ok_or("installation_evidence_unavailable")?;
        if lines.next().is_some() {
            return Err("installation_evidence_unavailable");
        }
        parse_uid_line(line)
    }
    fn parse_uid_line(line: &str) -> Result<u32> {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        if fields.len() != 5 || fields[0] != "Uid:" {
            return Err("installation_evidence_unavailable");
        }
        let values: Vec<u32> = fields[1..]
            .iter()
            .map(|field| {
                field
                    .parse()
                    .map_err(|_| "installation_evidence_unavailable")
            })
            .collect::<Result<_>>()?;
        Ok(values[1])
    }
    fn private_dir(meta: &Metadata, uid: u32) -> bool {
        meta.is_dir() && meta.uid() == uid && meta.mode() & 0o077 == 0
    }
    fn open_private_dir(parent: &File, name: &str, uid: u32) -> Result<File> {
        let pinned = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(fd_path(parent, name))
            .map_err(|e| error(&e, "installation_not_initialized"))?;
        if !private_dir(
            &pinned
                .metadata()
                .map_err(|_| "installation_evidence_unavailable")?,
            uid,
        ) {
            return Err("installation_evidence_not_private");
        }
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY)
            .open(format!(
                "/proc/self/fd/{}",
                std::os::fd::AsRawFd::as_raw_fd(&pinned)
            ))
            .map_err(|_| "installation_evidence_unavailable")
    }
    fn sha(value: &str) -> bool {
        value.len() == 40
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
    fn presence(parent: &File, name: &str) -> Result<bool> {
        match entry_metadata(parent, name) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err("installation_evidence_unavailable"),
        }
    }
    fn dir_or(parent: &File, name: &str, failure: &'static str) -> Result<File> {
        let metadata = metadata_at(parent, name).map_err(|e| {
            if e == "installation_release_missing" {
                failure
            } else {
                e
            }
        })?;
        if !metadata.is_dir() {
            return Err(failure);
        }
        match open_dir(parent, name, failure) {
            Ok(dir) => Ok(dir),
            Err("installation_release_missing") => Err(failure),
            Err(e) => Err(e),
        }
    }
    // Only return reviewed labels and counts. Never echo paths, settings,
    // file hashes or arbitrary fields from the private controller state.
    fn profile(state: &serde_json::Map<String, Value>) -> Result<Value> {
        let marker = |key: &str, expected: &str| match state.get(key) {
            None => Ok(false),
            Some(Value::String(s)) if s == expected => Ok(true),
            _ => Err(INVALID),
        };
        let functions = marker("nativeFunctionOwner", "native-functions-v1")?;
        let relay = marker("nativeRelayOwner", "native-relay-v1")?;
        let compose = marker("nativeComposeOwner", "native-compose-v1")?;
        if (compose && !relay) || (relay && !functions) {
            return Err(INVALID);
        }
        let inventory = match state.get("installedRuntimeFiles") {
            None => Value::Null,
            Some(Value::Array(files)) if !files.is_empty() => {
                let mut edge = 0usize;
                let mut delivery = 0usize;
                let mut python_relay = false;
                let mut previous = None;
                // The release controller persists a sorted set. Duplicates would
                // make the evidence ambiguous.
                for item in files {
                    let path = item.as_str().ok_or(INVALID)?;
                    if path.is_empty() || previous.is_some_and(|last| last >= path) {
                        return Err(INVALID);
                    }
                    previous = Some(path);
                    if path.starts_with("deploy/hostinger/selfhost/runtime/")
                        || path == "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc"
                        || (path.starts_with("supabase/functions/")
                            && ![".md", ".txt", ".ttf"]
                                .iter()
                                .any(|suffix| path.ends_with(suffix)))
                    {
                        edge += 1;
                    }
                    match path {
                        "scripts/mail-relay.py" => python_relay = true,
                        "deploy/hostinger/notification-mail/worker.py"
                        | "deploy/hostinger/notification-push/worker.mjs"
                        | "deploy/hostinger/company-course-webhook/worker.mjs" => delivery += 1,
                        _ => {}
                    }
                }
                if files
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|p| p.starts_with(native_inputs::NOTICES))
                {
                    if !relay {
                        return Err("installation_profile_mismatch");
                    }
                    // Earlier packages included retired Python host tools.
                    // Accept these only in historical installation evidence.
                    let previous = files.iter().filter_map(Value::as_str).filter(|path| {
                        !native_inputs::LEGACY_RESET.contains(path)
                            && !matches!(
                                *path,
                                "deploy/hostinger/maintenance/deployment_monitor.py"
                                    | "deploy/hostinger/maintenance/pg_preflight.py"
                                    | "deploy/hostinger/finance/native-database.py"
                            )
                    });
                    native_inputs::validate(previous, Some(compose))
                        .map_err(|_| "installation_profile_mismatch")?;
                }
                if (functions && (edge != 0 || delivery != 0)) || (relay && python_relay) {
                    return Err("installation_profile_mismatch");
                }
                serde_json::json!({"edgeInputs":edge,"legacyDeliveryWorkers":delivery,"pythonRelay":python_relay})
            }
            _ => return Err(INVALID),
        };
        Ok(serde_json::json!({
            "nativeFunctionsRecorded":functions,"nativeRelayRecorded":relay,
            "nativeComposeRecorded":compose,"inventory":inventory
        }))
    }
    include!("residual_paths.rs");
    include!("residuals.rs");
    enum Mode {
        Basic,
        Profile,
        Residuals,
    }
    fn run(root: &Path) -> Result<Value> {
        inspect(root, Mode::Basic)
    }
    fn inspect(root: &Path, mode: Mode) -> Result<Value> {
        if !root.is_absolute()
            || root
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        {
            return Err("installation_evidence_unavailable");
        }
        let uid = parse_euid()?;
        let mut current = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open("/")
            .map_err(|_| "installation_evidence_unavailable")?;
        for component in root.components() {
            if let Component::Normal(part) = component {
                let part = part.to_str().ok_or("installation_evidence_unavailable")?;
                current = open_dir(&current, part, "installation_not_initialized")?;
            }
        }
        // Resolve every root component without following links; the privileged
        // root therefore has to be spelled as its physical absolute path.
        let private = open_private_dir(&current, "private", uid)?;
        let control = open_private_dir(&private, "updates", uid)?;
        let lock = private_file(
            &control,
            "updater.lock",
            uid,
            "installation_not_initialized",
        )?;
        match lock.try_lock_shared() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err("installation_update_running"),
            Err(TryLockError::Error(_)) => return Err("installation_evidence_unavailable"),
        }
        let state_file = private_file(&control, "state.json", uid, "installation_not_initialized")?;
        let mut raw = Vec::new();
        state_file
            .take(MAX_STATE + 1)
            .read_to_end(&mut raw)
            .map_err(|_| "installation_evidence_unavailable")?;
        if raw.len() as u64 > MAX_STATE {
            return Err("installation_state_invalid");
        }
        let state: Value =
            serde_json::from_slice(&raw).map_err(|_| "installation_state_invalid")?;
        let state = state.as_object().ok_or("installation_state_invalid")?;
        if state.get("manualRecoveryRequired") == Some(&Value::Bool(true)) {
            return Err("installation_recovery_required");
        }
        let www = match open_dir(&current, "www", "installation_release_mismatch") {
            Ok(www) => Some(www),
            Err("installation_release_mismatch") => None,
            Err(e) => return Err(e),
        };
        if let Some(www) = &www
            && presence(www, "maintenance.enabled")?
        {
            return Err("installation_maintenance_active");
        }
        let commit = match state.get("currentCommit") {
            None | Some(Value::Null) => return Err("installation_not_initialized"),
            Some(Value::String(value)) if sha(value) => value,
            _ => return Err("installation_state_invalid"),
        };
        let www = www.ok_or("installation_release_mismatch")?;
        let current_meta = metadata_at(&www, "current").map_err(|e| {
            if e == "installation_release_missing" {
                "installation_release_mismatch"
            } else {
                e
            }
        })?;
        if !current_meta.file_type().is_symlink() {
            return Err("installation_release_mismatch");
        }
        let target = fs::read_link(fd_path(&www, "current"))
            .map_err(|e| error(&e, "installation_release_mismatch"))?;
        if target != Path::new(&format!("releases/{commit}")) {
            return Err("installation_release_mismatch");
        }
        let releases = dir_or(&www, "releases", "installation_release_missing")?;
        let release = dir_or(&releases, commit, "installation_release_missing")?;
        let index = metadata_at(&release, "index.html")?;
        if !index.is_file() || index.len() == 0 {
            return Err("installation_release_missing");
        }
        // Re-read the live link at the end while still holding updater.lock.
        let final_target =
            fs::read_link(fd_path(&www, "current")).map_err(|_| "installation_release_mismatch")?;
        if final_target != target {
            return Err("installation_release_mismatch");
        }
        let mut evidence = serde_json::json!({"status":"installed","version":format!("cms-dev-{commit}"),"commit":commit});
        if !matches!(mode, Mode::Basic) {
            evidence["profile"] = profile(state)?;
        }
        if matches!(mode, Mode::Residuals) {
            evidence["residuals"] = residuals(&current, state)?;
        }
        Ok(evidence)
    }
    pub(super) fn dispatch(args: &[std::ffi::OsString]) -> Option<Result<Value>> {
        let mode = args.first()?;
        let with_profile = mode == "--installed-profile";
        let with_residuals = mode == "--installed-residuals";
        if !with_profile && !with_residuals && mode != "--installed" {
            return None;
        }
        if args.len() != 3 || args[1] != "--root" {
            return Some(Err(if with_residuals {
                "usage: luminovia-release-check --installed-residuals --root ABSOLUTE_PATH"
            } else if with_profile {
                "usage: luminovia-release-check --installed-profile --root ABSOLUTE_PATH"
            } else {
                "usage: luminovia-release-check --installed --root ABSOLUTE_PATH"
            }));
        }
        let root = PathBuf::from(&args[2]);
        Some(if with_residuals {
            inspect(&root, Mode::Residuals)
        } else if with_profile {
            inspect(&root, Mode::Profile)
        } else {
            run(&root)
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::fs::{self, OpenOptions};
        use std::os::unix::fs::{PermissionsExt, symlink};
        use std::sync::atomic::{AtomicU64, Ordering};

        const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
        static NEXT: AtomicU64 = AtomicU64::new(0);

        struct Fixture(PathBuf);

        impl Fixture {
            fn new() -> Self {
                let id = NEXT.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "luminovia-installed-probe-{}-{id}",
                    std::process::id()
                ));
                assert!(path.starts_with(std::env::temp_dir()));
                fs::create_dir(&path).unwrap();
                let fixture = Self(path);
                fixture.dir("private");
                fixture.dir("private/updates");
                fixture.file("private/updates/updater.lock", b"");
                fixture.state(&format!(r#"{{"currentCommit":"{COMMIT}"}}"#));
                fixture.dir("www");
                fixture.dir("www/releases");
                fixture.dir(&format!("www/releases/{COMMIT}"));
                fixture.file(&format!("www/releases/{COMMIT}/index.html"), b"ok");
                symlink(format!("releases/{COMMIT}"), fixture.0.join("www/current")).unwrap();
                fixture
            }
            fn dir(&self, path: &str) {
                let path = self.0.join(path);
                fs::create_dir_all(&path).unwrap();
                fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
            }
            fn file(&self, path: &str, bytes: &[u8]) {
                let path = self.0.join(path);
                fs::write(&path, bytes).unwrap();
                fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
            }
            fn state(&self, value: &str) {
                self.file("private/updates/state.json", value.as_bytes());
            }
        }

        impl Drop for Fixture {
            fn drop(&mut self) {
                assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
                assert!(
                    self.0
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with(&format!(
                            "luminovia-installed-probe-{}-",
                            std::process::id()
                        ))
                );
                fs::remove_dir_all(&self.0).unwrap();
            }
        }

        #[test]
        fn valid_fixture_returns_installed_release() {
            let fixture = Fixture::new();
            let result = run(&fixture.0).unwrap();
            assert_eq!(result["status"], "installed");
            assert_eq!(result["version"], format!("cms-dev-{COMMIT}"));
            assert_eq!(result["commit"], COMMIT);
        }

        #[test]
        fn exclusive_updater_lock_reports_busy() {
            let fixture = Fixture::new();
            let lock = OpenOptions::new()
                .read(true)
                .write(true)
                .open(fixture.0.join("private/updates/updater.lock"))
                .unwrap();
            lock.try_lock().unwrap();
            assert_eq!(run(&fixture.0), Err("installation_update_running"));
        }

        #[test]
        fn private_permissions_are_enforced() {
            let fixture = Fixture::new();
            fs::set_permissions(fixture.0.join("private"), fs::Permissions::from_mode(0o755))
                .unwrap();
            assert_eq!(run(&fixture.0), Err("installation_evidence_not_private"));
        }

        #[test]
        fn recovery_failure_precedes_maintenance() {
            let fixture = Fixture::new();
            fixture.state(&format!(
                r#"{{"currentCommit":"{COMMIT}","manualRecoveryRequired":true}}"#
            ));
            fixture.file("www/maintenance.enabled", b"");
            assert_eq!(run(&fixture.0), Err("installation_recovery_required"));
        }

        #[test]
        fn invalid_or_missing_state_has_stable_failure() {
            let fixture = Fixture::new();
            fixture.state("not-json");
            assert_eq!(run(&fixture.0), Err("installation_state_invalid"));
            fs::remove_file(fixture.0.join("private/updates/state.json")).unwrap();
            assert_eq!(run(&fixture.0), Err("installation_not_initialized"));
        }

        #[test]
        fn maintenance_and_current_mismatch_are_reported() {
            let fixture = Fixture::new();
            fixture.file("www/maintenance.enabled", b"");
            assert_eq!(run(&fixture.0), Err("installation_maintenance_active"));
            fs::remove_file(fixture.0.join("www/maintenance.enabled")).unwrap();
            fs::remove_file(fixture.0.join("www/current")).unwrap();
            symlink(
                "releases/ffffffffffffffffffffffffffffffffffffffff",
                fixture.0.join("www/current"),
            )
            .unwrap();
            assert_eq!(run(&fixture.0), Err("installation_release_mismatch"));
        }

        #[test]
        fn missing_release_and_symlinked_evidence_fail_closed() {
            let fixture = Fixture::new();
            fs::remove_dir_all(fixture.0.join(format!("www/releases/{COMMIT}"))).unwrap();
            assert_eq!(run(&fixture.0), Err("installation_release_missing"));
            fs::remove_file(fixture.0.join("private/updates/state.json")).unwrap();
            symlink("/etc/passwd", fixture.0.join("private/updates/state.json")).unwrap();
            assert_eq!(run(&fixture.0), Err("installation_evidence_unavailable"));
            fs::remove_file(fixture.0.join("private/updates/updater.lock")).unwrap();
            symlink(
                "/etc/passwd",
                fixture.0.join("private/updates/updater.lock"),
            )
            .unwrap();
            assert_eq!(run(&fixture.0), Err("installation_evidence_unavailable"));
        }

        #[test]
        fn uid_parser_requires_one_label_and_four_numeric_columns() {
            assert_eq!(parse_uid_line("Uid:\t10\t20\t30\t40"), Ok(20));
            for line in ["Uid: 10 20 30", "Uid: 10 20 nope 40", "UID: 10 20 30 40"] {
                assert_eq!(
                    parse_uid_line(line),
                    Err("installation_evidence_unavailable")
                );
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn dispatch(
    args: &[std::ffi::OsString],
) -> Option<std::result::Result<serde_json::Value, &'static str>> {
    linux::dispatch(args)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn dispatch(
    args: &[std::ffi::OsString],
) -> Option<std::result::Result<serde_json::Value, &'static str>> {
    (args.first().is_some_and(|arg| {
        arg == "--installed" || arg == "--installed-profile" || arg == "--installed-residuals"
    }))
    .then_some(Err("installation_evidence_unavailable"))
}
