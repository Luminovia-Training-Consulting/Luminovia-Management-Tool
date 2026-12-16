//! Local Academy database target facts. The planner must never receive the
//! full environment, customer configuration, or staged release receipt.
use serde_json::{Value, json};
use std::{io, path::Path};

fn invalid() -> io::Error {
    io::Error::other("academy_database_runtime_path")
}

fn mismatch() -> io::Error {
    io::Error::other("academy_database_runtime_release_mismatch")
}

fn storage(flag: Option<&str>) -> io::Result<()> {
    match flag {
        None | Some("0") => Ok(()),
        Some("1") => Err(io::Error::other("academy_native_operator_required")),
        _ => Err(io::Error::other("academy_invalid_storage_mode")),
    }
}

const KEYS: &[&str] = &[
    "ACADEMY_INSTALLATION_ID",
    "ACADEMY_EDITION",
    "COMPOSE_PROJECT_NAME",
    "PORTAL_BACKEND_NETWORK",
    "PORTAL_DATA_DIR",
    "PORTAL_WWW_DIR",
    "POSTGRES_DB",
];

const MAIL_KEYS: &[&str] = &[
    "ACADEMY_MAIL_SOCKET_DIR",
    "ACADEMY_MAIL_CREDENTIAL_DIR",
    "ACADEMY_MAIL_BINARY_DIR",
    "ACADEMY_MAIL_WORKER_UID",
    "ACADEMY_MAIL_WORKER_GID",
];

// Missing mail settings select the default profile. A partially provisioned
// host must not silently switch profiles. Keep all five values local.
fn native_mail(values: &Value) -> io::Result<bool> {
    if MAIL_KEYS.iter().all(|&key| values.get(key).is_none()) {
        return Ok(false);
    }
    for &key in MAIL_KEYS {
        let value = values[key].as_str().ok_or_else(mismatch)?;
        let valid = if key.ends_with("_DIR") {
            value.starts_with('/')
                && value.trim() == value
                && !value.chars().any(char::is_control)
                && value.split('/').any(|part| !matches!(part, "" | "."))
                && !value.split('/').any(|part| part == "..")
        } else {
            // Linux reserves (uid_t)-1. Compose also treats leading zeroes
            // ambiguously when interpreting an unquoted numeric value.
            !value.starts_with('0')
                && value.bytes().all(|c| c.is_ascii_digit())
                && value.parse::<u32>().is_ok_and(|id| id > 0 && id < u32::MAX)
        };
        if !valid {
            return Err(mismatch());
        }
    }
    Ok(true)
}

// Generated runtime files use single-line KEY='value' records. Also accept
// plain and double-quoted literals, comments and export. Reject ambiguous
// interpolation and duplicate target keys instead of guessing Compose's value.
fn runtime(text: &str) -> io::Result<(Value, bool)> {
    let mut values = json!({});
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line
            .strip_prefix("export")
            .filter(|s| s.starts_with(char::is_whitespace))
            .unwrap_or(line);
        let (key, raw) = line.split_once('=').ok_or_else(mismatch)?;
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return Err(mismatch());
        }
        let raw = raw.trim();
        let value = match raw.chars().next() {
            Some(q @ ('\'' | '"' | '`')) => {
                let (value, tail) = raw[1..].split_once(q).ok_or_else(mismatch)?;
                if !tail.trim().is_empty() && !tail.trim_start().starts_with('#') {
                    return Err(mismatch());
                }
                value
            }
            _ => {
                let v = raw.split('#').next().unwrap_or_default().trim();
                if v.contains(['\'', '"', '`']) {
                    return Err(mismatch());
                }
                v
            }
        };
        if !KEYS.contains(&key) && !MAIL_KEYS.contains(&key) && key != "PORTAL_RUST_STORAGE_ONLY" {
            continue;
        }
        if values.get(key).is_some() || value.contains(['$', '\\', '\0']) {
            return Err(mismatch());
        }
        values[key] = Value::from(value);
    }
    storage(values["PORTAL_RUST_STORAGE_ONLY"].as_str())?;
    Ok((pick(&values, KEYS)?, native_mail(&values)?))
}

fn pick(object: &Value, keys: &[&str]) -> io::Result<Value> {
    let mut out = json!({});
    for &key in keys {
        if let Some(value) = object.get(key) {
            if !value.is_string() && !(key == "version" && value.is_u64()) {
                return Err(mismatch());
            }
            out[key] = value.clone();
        }
    }
    Ok(out)
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod host {
    use super::*;
    use std::{
        fs::{self, File, OpenOptions},
        io::Read,
        os::{
            fd::AsRawFd,
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
    };

    // Linux open(2) flags for the two release architectures. With O_PATH
    // even a racing FIFO or device is never opened for reading.
    const O_PATH: i32 = 0o10000000;
    const O_NOFOLLOW: i32 = if cfg!(target_arch = "aarch64") {
        0x8000
    } else {
        0x20000
    };

    fn child(parent: &File, name: &str) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .custom_flags(O_PATH | O_NOFOLLOW)
            .open(format!("/proc/self/fd/{}/{name}", parent.as_raw_fd()))
            .map_err(|_| invalid())
    }

    fn read(parent: &File, name: &str) -> io::Result<String> {
        let file = child(parent, name)?;
        let before = file.metadata()?;
        if !before.is_file() || before.nlink() != 1 || !(1..=16_384).contains(&before.len()) {
            return Err(io::Error::other("academy_staging_input_file"));
        }
        let mut data = String::new();
        File::open(format!("/proc/self/fd/{}", file.as_raw_fd()))?
            .take(before.len() + 1)
            .read_to_string(&mut data)
            .map_err(|_| mismatch())?;
        let after = file.metadata()?;
        if data.len() as u64 != before.len()
            || before.len() != after.len()
            || after.nlink() != 1
            || before.mtime() != after.mtime()
            || before.mtime_nsec() != after.mtime_nsec()
            || before.ctime() != after.ctime()
            || before.ctime_nsec() != after.ctime_nsec()
        {
            return Err(io::Error::other("academy_staging_input_changed"));
        }
        Ok(data)
    }

    pub(super) fn load(root: &Path) -> io::Result<(Value, Value, Value, bool)> {
        let text = root
            .to_str()
            .and_then(|s| s.strip_prefix('/'))
            .ok_or_else(invalid)?;
        let mut dir = File::open("/")?;
        for component in text.split('/') {
            if matches!(component, "" | "." | "..") {
                return Err(invalid());
            }
            dir = child(&dir, component)?;
            if !dir.metadata()?.is_dir() {
                return Err(invalid());
            }
        }
        let uid = fs::read_to_string("/proc/self/status")?
            .lines()
            .find_map(|s| {
                s.strip_prefix("Uid:")?
                    .split_whitespace()
                    .next()?
                    .parse::<u32>()
                    .ok()
            })
            .ok_or_else(invalid)?;
        let meta = dir.metadata()?;
        if meta.mode() & 0o077 != 0 || meta.uid() != uid {
            return Err(invalid());
        }
        let browser = child(&dir, "browser")?;
        if !browser.metadata()?.is_dir() {
            return Err(invalid());
        }
        let identity =
            serde_json::from_str(&read(&dir, "installation.json")?).map_err(|_| mismatch())?;
        let receipt =
            serde_json::from_str(&read(&browser, "release.json")?).map_err(|_| mismatch())?;
        let (env, native_mail) = runtime(&read(&dir, "runtime.env")?)?;
        Ok((identity, receipt, env, native_mail))
    }
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub(crate) fn facts(root: &Path, expected: &Value) -> io::Result<Value> {
    if let Some(flag) = std::env::var_os("PORTAL_RUST_STORAGE_ONLY") {
        storage(Some(flag.to_str().ok_or_else(mismatch)?))?;
    }
    payload(root, expected, host::load(root)?)
}

fn payload(
    root: &Path,
    expected: &Value,
    (identity, receipt, runtime, native_mail): (Value, Value, Value, bool),
) -> io::Result<Value> {
    let mut safe = pick(&receipt, &["version", "state"])?;
    safe["release"] = pick(
        &receipt["release"],
        &["installation_id", "edition", "source_revision"],
    )?;
    Ok(json!({
        "mode":"database", "root":root, "native_mail":native_mail,
        "identity":pick(&identity,&["version","browser_directory","installation_id","edition","portal_origin","api_base_url","compose_project","backend_network","data_directory","backup_directory"])?,
        "runtime":runtime,
        "expected":pick(expected,&["installation_id","edition","release_commit"])?,
        "receipt":safe,
    }))
}

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
pub(crate) fn facts(_: &Path, _: &Value) -> io::Result<Value> {
    Err(invalid())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_unambiguous_target_literals_are_exported() {
        let env = runtime("# generated\r\nexport POSTGRES_DB='postgres' # db\nSECRET='private'\nPORTAL_RUST_STORAGE_ONLY=0\n").unwrap();
        assert_eq!(env, (json!({"POSTGRES_DB":"postgres"}), false));
        for text in [
            "POSTGRES_DB=one\nPOSTGRES_DB=two",
            "POSTGRES_DB=$OTHER",
            "POSTGRES_DB='missing",
            "PORTAL_RUST_STORAGE_ONLY='1'",
            "PORTAL_RUST_STORAGE_ONLY=maybe",
        ] {
            assert!(runtime(text).is_err());
        }
    }

    #[test]
    fn native_mail_requires_a_complete_profile_and_exposes_only_the_flag() {
        let input = "ACADEMY_MAIL_SOCKET_DIR=/run/mail\nACADEMY_MAIL_CREDENTIAL_DIR='/private/mail'\nACADEMY_MAIL_BINARY_DIR=/opt/mail\nACADEMY_MAIL_WORKER_UID=1234\nACADEMY_MAIL_WORKER_GID=2345\nMAIL_RELAY_PASSWORD=secret";
        let (env, enabled) = runtime(input).unwrap();
        let data = payload(
            Path::new("/srv/academy"),
            &json!({}),
            (json!({}), json!({}), env, enabled),
        )
        .unwrap();
        assert_eq!(data["native_mail"], true);
        assert_eq!(data["runtime"], json!({}));
        for key in MAIL_KEYS {
            let omitted = input
                .lines()
                .filter(|line| !line.starts_with(*key))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(runtime(&omitted).is_err());
        }
        for bad in ["", "relative", "/", "/tmp/../other", "$HOME"] {
            assert!(runtime(&input.replace("/run/mail", bad)).is_err());
        }
        for bad in [
            "",
            "0",
            "012",
            "+1",
            "-1",
            "abc",
            "4294967295",
            "4294967296",
        ] {
            for id in ["1234", "2345"] {
                assert!(runtime(&input.replace(id, bad)).is_err());
            }
        }
        assert!(runtime(&format!("{input}\nACADEMY_MAIL_WORKER_UID=999")).is_err());
    }

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    #[test]
    fn private_runtime_rejects_aliases_and_excess_input() {
        use std::{
            fs,
            os::unix::fs::{PermissionsExt, symlink},
        };
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("runtime");
        fs::create_dir_all(root.join("browser")).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(
            root.join("installation.json"),
            r#"{"version":1,"private":"secret"}"#,
        )
        .unwrap();
        fs::write(
            root.join("browser/release.json"),
            r#"{"release":{"source_revision":"abc","extra":"secret"}}"#,
        )
        .unwrap();
        let env = root.join("runtime.env");
        fs::write(&env, "POSTGRES_DB=postgres\nPASSWORD=secret").unwrap();
        let payload = payload(
            &root,
            &json!({"edition":"customer-managed","extra":"secret"}),
            host::load(&root).unwrap(),
        )
        .unwrap();
        assert_eq!(
            payload["receipt"]["release"],
            json!({"source_revision":"abc"})
        );
        assert_eq!(payload["identity"], json!({"version":1}));
        assert_eq!(payload["native_mail"], false);
        assert!(!payload.to_string().contains("secret"));
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(host::load(&root).is_err());
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        fs::hard_link(&env, root.join("other")).unwrap();
        assert!(host::load(&root).is_err());
        fs::remove_file(&env).unwrap();
        symlink("other", &env).unwrap();
        assert!(host::load(&root).is_err());
        fs::remove_file(&env).unwrap();
        fs::write(&env, vec![b'x'; 16_385]).unwrap();
        assert!(host::load(&root).is_err());
    }
}
