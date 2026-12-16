//! Dedicated Academy upgrade checks. Only the public verification key enters
//! the child environment. The signed envelope and target facts travel on stdin.
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const LIMIT: usize = 16_384;
const VERIFY: &str = "PORTAL_ACADEMY_VERIFY_KEY";

fn invalid() -> io::Error {
    io::Error::other("academy_migration_target")
}

// Match the operator's canonical-path and owner checks. Read from the same
// descriptor that passed inspection. Reject mutable or linked trust anchors.
#[cfg(target_os = "linux")]
fn trusted(path: &Path, binary: bool) -> io::Result<File> {
    use std::{
        fs,
        os::{
            fd::AsRawFd,
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
    };
    // O_PATH prevents a swapped FIFO or device from blocking before fstat.
    const O_PATH: i32 = 0o10000000;
    let pinned = fs::OpenOptions::new()
        .read(true)
        .custom_flags(O_PATH)
        .open(path)?;
    let fd = format!("/proc/self/fd/{}", pinned.as_raw_fd());
    if !path.is_absolute() || fs::read_link(&fd)?.as_os_str() != path.as_os_str() {
        return Err(invalid());
    }
    let before = pinned.metadata()?;
    let uid = fs::metadata("/proc/self")?.uid();
    if !before.is_file()
        || ![0, uid].contains(&before.uid())
        || before.mode() & 0o6022 != 0
        || if binary {
            before.mode() & 0o111 == 0
        } else {
            before.nlink() != 1 || before.mode() & 0o111 != 0
        }
    {
        return Err(invalid());
    }
    if binary { Ok(pinned) } else { File::open(fd) }
}

#[cfg(not(target_os = "linux"))]
fn trusted(_: &Path, _: bool) -> io::Result<File> {
    Err(invalid())
}

fn text(path: &Path, limit: usize) -> io::Result<String> {
    let mut value = String::new();
    trusted(path, false)
        .and_then(|f| f.take(limit as u64 + 1).read_to_string(&mut value))
        .map_err(|_| invalid())?;
    if value.is_empty() || value.len() > limit || value.contains('\0') {
        return Err(invalid());
    }
    Ok(value)
}

fn exchange(mut command: Command, input: Vec<u8>, timeout: Duration) -> io::Result<Value> {
    let deadline = Instant::now() + timeout;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| invalid())?;
    let result = (|| {
        let mut stdin = child.stdin.take().ok_or_else(invalid)?;
        let stdout = child.stdout.take().ok_or_else(invalid)?;
        let (send, receive) = mpsc::channel();
        // Both native commands consume a complete request before answering.
        // Cover blocked writes, oversized replies and a hung exit with one deadline.
        thread::Builder::new()
            .spawn(move || {
                if stdin.write_all(&input).is_err() {
                    return;
                }
                drop(stdin);
                let mut bytes = Vec::new();
                if stdout
                    .take(LIMIT as u64 + 1)
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && bytes.len() <= LIMIT
                {
                    let _ = send.send(bytes);
                }
            })
            .map_err(|_| invalid())?;
        let bytes = receive
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| invalid())?;
        while Instant::now() < deadline {
            match child.try_wait().map_err(|_| invalid())? {
                Some(status) if status.success() => {
                    return serde_json::from_slice(&bytes).map_err(|_| invalid());
                }
                Some(_) => return Err(invalid()),
                None => thread::sleep(Duration::from_millis(5)),
            }
        }
        Err(invalid())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[cfg(target_os = "linux")]
fn invoke(request: Value, key: Option<&str>) -> io::Result<Value> {
    use std::os::fd::AsRawFd;
    let (binary, mode, limit) = if key.is_some() {
        ("PORTAL_ACADEMY_OPERATOR_BIN", "--verify-licence", 65_536)
    } else {
        ("LUMINOVIA_MAINTENANCE_BINARY", "--academy-target", LIMIT)
    };
    let input = serde_json::to_vec(&request).map_err(|_| invalid())?;
    if input.len() > limit {
        return Err(invalid());
    }
    let path = std::env::var_os(binary)
        .ok_or_else(|| io::Error::other("academy_native_operator_required"))?;
    let file = trusted(Path::new(&path), true)
        .map_err(|_| io::Error::other("academy_native_operator_required"))?;
    // Pin the executable through execve, even if its installation path changes.
    let mut command = Command::new(format!("/proc/self/fd/{}", file.as_raw_fd()));
    command.env_clear().arg(mode);
    if let Some(key) = key {
        command.env(VERIFY, key);
    }
    exchange(command, input, Duration::from_secs(15))
}

#[cfg(not(target_os = "linux"))]
fn invoke(_: Value, _: Option<&str>) -> io::Result<Value> {
    Err(invalid())
}

fn binding(expected: &Value) -> io::Result<Value> {
    let id = expected["installation_id"].as_str().ok_or_else(invalid)?;
    let revision = expected["release_commit"].as_str().ok_or_else(invalid)?;
    let lower_hex = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    };
    if !id.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        || !lower_hex(&id.replace('-', ""))
        || revision.len() != 40
        || !lower_hex(revision)
        || !matches!(
            expected["edition"].as_str(),
            Some("customer-managed" | "customer-self-hosted")
        )
    {
        return Err(invalid());
    }
    Ok(json!({"installation_id":id,"edition":expected["edition"],"release_commit":revision}))
}

fn active(reply: &Value, expected: &Value) -> io::Result<()> {
    if reply["state"] != "active" || binding(&reply["terms"])? != *expected {
        return Err(invalid());
    }
    Ok(())
}

pub(crate) fn verify(licence: &Path, key: &Path, expected: &Value) -> io::Result<()> {
    let expected = binding(expected)?;
    let envelope = text(licence, LIMIT + 2)?;
    let key = text(key, 4096)?;
    if !key.starts_with("-----BEGIN PUBLIC KEY-----")
        || !key.trim_end().ends_with("-----END PUBLIC KEY-----")
        || key.matches("-----BEGIN").count() != 1
        || envelope.trim().len() > LIMIT
    {
        return Err(invalid());
    }
    let mut request = expected.clone();
    request["envelope"] = json!(envelope.trim());
    request["observed_ms"] = json!(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| invalid())?
            .as_millis()
    );
    active(&invoke(request, Some(&key))?, &expected)
}

fn target(facts: &Value) -> io::Result<Value> {
    if facts["mode"] != "database" {
        return Err(invalid());
    }
    let pick = |source: &Value, fields: &[&str]| -> Value {
        fields
            .iter()
            .map(|&name| (name.to_owned(), source[name].clone()))
            .collect()
    };
    let receipt = &facts["receipt"];
    Ok(json!({
        "mode":"database", "root":facts["root"], "expected":binding(&facts["expected"])?,
        "identity":pick(&facts["identity"], &["version","installation_id","edition","compose_project","browser_directory","data_directory"]),
        "runtime":pick(&facts["runtime"], &["COMPOSE_PROJECT_NAME","ACADEMY_INSTALLATION_ID","ACADEMY_EDITION","PORTAL_BACKEND_NETWORK","PORTAL_DATA_DIR","PORTAL_WWW_DIR","POSTGRES_DB"]),
        "receipt":{"version":receipt["version"],"state":receipt["state"],
            "release":pick(&receipt["release"], &["installation_id","edition","source_revision"])}
    }))
}

pub(crate) fn project(facts: &Value) -> io::Result<String> {
    let request = target(facts)?;
    let id = request["expected"]["installation_id"]
        .as_str()
        .ok_or_else(invalid)?;
    let project = format!("academy-{}", id.replace('-', ""));
    if invoke(request, None)?["project"] != project {
        return Err(invalid());
    }
    Ok(project)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    fn expected() -> Value {
        json!({"installation_id":"11111111-2222-3333-4444-555555555555",
            "edition":"customer-managed", "release_commit":"a".repeat(40)})
    }

    #[test]
    fn only_active_exact_licence_binding_is_accepted() {
        let expected = expected();
        let reply = json!({"state":"active", "terms":expected});
        active(&reply, &expected).unwrap();
        for field in ["installation_id", "edition", "release_commit"] {
            let mut altered = reply.clone();
            altered["terms"][field] = Value::Null;
            assert!(active(&altered, &expected).is_err());
        }
        let mut other = expected.clone();
        other["release_commit"] = json!("d".repeat(40));
        assert!(active(&reply, &other).is_err());
        for state in ["not-yet-valid", "grace", "expired", ""] {
            assert!(active(&json!({"state":state,"terms":expected}), &expected).is_err());
        }
    }

    #[test]
    fn planner_receives_only_target_fields() {
        let input = json!({"mode":"database","root":"/fixture","expected":expected(),
                "identity":{"version":1,"private":"secret"},"runtime":{"POSTGRES_DB":"postgres","PASSWORD":"secret"},
                "receipt":{"release":{"key":"secret"}},"extra":"secret"});
        let facts = target(&input).unwrap();
        assert_eq!(facts["runtime"]["POSTGRES_DB"], "postgres");
        assert!(!facts.to_string().contains("secret"));
    }

    #[test]
    fn trusted_paths_reject_links_unsafe_modes_and_large_inputs() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let path = root.join("fixture");
        fs::write(&path, "value")?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
        assert_eq!(text(&path, 5)?, "value");
        assert!(text(&path, 4).is_err());
        assert!(trusted(&path, true).is_err());
        symlink(&path, root.join("link"))?;
        assert!(text(&root.join("link"), 5).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
        assert!(trusted(&path, true).is_ok());
        for mode in [0o775, 0o757, 0o4755, 0o2755] {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode))?;
            assert!(trusted(&path, true).is_err());
        }
        Ok(())
    }

    #[test]
    fn private_exchange_rejects_timeout_oversize_and_nonzero_exit() {
        let run = |script: &str, ms| {
            let mut shell = Command::new("/bin/sh");
            shell.env_clear().args(["-c", script]);
            exchange(shell, Vec::new(), Duration::from_millis(ms))
        };
        assert_eq!(run("echo true", 2000).unwrap(), json!(true));
        for script in [
            "echo private >&2; echo true; exit 1",
            "echo private",
            "printf '%20000s' true",
        ] {
            assert_eq!(
                run(script, 2000).unwrap_err().to_string(),
                "academy_migration_target"
            );
        }
        assert!(run("exec 1>&-; exec /bin/sleep 5", 50).is_err());
    }
}
