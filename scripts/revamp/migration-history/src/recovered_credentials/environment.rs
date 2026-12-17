//! Bounded, private reads of restored environment files.
//!
//! Values stay in zeroizing buffers and errors intentionally contain no file
//! contents, keys, or credential values.
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
};
use zeroize::Zeroizing;

const MAX_ENVIRONMENT: u64 = 1 << 20;

fn failure() -> String {
    "invalid recovered private environment".to_owned()
}

#[cfg(unix)]
fn owned_private(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    let uid = rustix::process::geteuid().as_raw();
    meta.is_file() && meta.uid() == uid && meta.mode() & 0o077 == 0 && meta.nlink() == 1
}

#[cfg(not(unix))]
fn owned_private(meta: &fs::Metadata) -> bool {
    meta.is_file()
}

fn no_symlink_components(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err(failure());
    }
    let mut current = PathBuf::new();
    for component in path.components() {
        match component {
            Component::RootDir => current.push("/"),
            Component::Normal(part) => {
                current.push(part);
                let metadata = fs::symlink_metadata(&current).map_err(|_| failure())?;
                if metadata.file_type().is_symlink() {
                    return Err(failure());
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::Prefix(_) => return Err(failure()),
        }
    }
    Ok(())
}

/// Read a single private regular file without following its final symlink.
pub(super) fn read_private(path: &Path) -> Result<Zeroizing<String>, String> {
    no_symlink_components(path)?;
    let before = fs::symlink_metadata(path).map_err(|_| failure())?;
    if !owned_private(&before) || before.len() > MAX_ENVIRONMENT {
        return Err(failure());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // NONBLOCK prevents an attacker swapping in a FIFO between metadata
        // and open; NOFOLLOW prevents a final-component symlink traversal.
        use rustix::fs::OFlags;
        options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    let mut file = options.open(path).map_err(|_| failure())?;
    let opened = file.metadata().map_err(|_| failure())?;
    if !owned_private(&opened) || opened.len() > MAX_ENVIRONMENT || !same_file(&before, &opened) {
        return Err(failure());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    file.by_ref()
        .take(MAX_ENVIRONMENT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| failure())?;
    if bytes.len() as u64 > MAX_ENVIRONMENT {
        return Err(failure());
    }
    let after = file.metadata().map_err(|_| failure())?;
    let current = fs::symlink_metadata(path).map_err(|_| failure())?;
    if !same_file(&opened, &after)
        || !same_file(&opened, &current)
        || after.len() != bytes.len() as u64
    {
        return Err(failure());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| failure())?;
    Ok(Zeroizing::new(text.to_owned()))
}

#[cfg(unix)]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
        && a.len() == b.len()
}

#[cfg(not(unix))]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

fn parse(text: &str) -> Result<BTreeMap<String, Zeroizing<String>>, String> {
    let mut values = BTreeMap::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, quoted) = line.split_once("='").ok_or_else(failure)?;
        let value = quoted.strip_suffix('\'').ok_or_else(failure)?;
        if !valid_key(key) || value.contains(['\'', '\r', '\n', '\0']) || values.contains_key(key) {
            return Err(failure());
        }
        values.insert(key.to_owned(), Zeroizing::new(value.to_owned()));
    }
    Ok(values)
}

fn valid_key(key: &str) -> bool {
    let mut chars = key.bytes();
    chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}

fn required<'a>(
    map: &'a BTreeMap<String, Zeroizing<String>>,
    key: &str,
) -> Result<&'a str, String> {
    map.get(key)
        .map(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .ok_or_else(failure)
}

/// Return the restored database password and service key, validating the
/// optional notification worker environment against the main environment.
pub(super) fn load(
    temporary: &Path,
    notification: bool,
) -> Result<(Zeroizing<String>, Zeroizing<String>), String> {
    let root = temporary.join("filesystem/opt/luminovia-portal/private");
    let environment = parse(&read_private(&root.join("selfhost.env"))?)?;
    let password = required(&environment, "POSTGRES_PASSWORD")?;
    let service = required(&environment, "SERVICE_ROLE_KEY")?;
    if notification {
        let mail = parse(&read_private(&root.join("selfhost.env.notification.env"))?)?;
        if required(&mail, "PORTAL_NOTIFICATION_SERVICE_KEY")? != service
            || required(&mail, "PORTAL_NOTIFICATION_SMTP_USERNAME")?
                != required(&environment, "MAIL_RELAY_USERNAME")?
            || required(&mail, "PORTAL_NOTIFICATION_SMTP_PASSWORD")?
                != required(&environment, "MAIL_RELAY_PASSWORD")?
            || required(&mail, "PORTAL_NOTIFICATION_SMTP_PORT")? != "2526"
            || !matches!(
                required(&mail, "PORTAL_NOTIFICATION_MAIL_ENABLED")?,
                "true" | "false"
            )
        {
            return Err(failure());
        }
    }
    Ok((
        Zeroizing::new(password.to_owned()),
        Zeroizing::new(service.to_owned()),
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    fn write_private(path: &Path, contents: &str) {
        fs::write(path, contents).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("filesystem/opt/luminovia-portal/private");
        fs::create_dir_all(&root).unwrap();
        (tmp, root)
    }

    #[test]
    fn loads_credentials_and_checks_notification_pairing() {
        let (tmp, root) = fixture();
        write_private(
            &root.join("selfhost.env"),
            "POSTGRES_PASSWORD='db-secret'\nSERVICE_ROLE_KEY='service-secret'\nMAIL_RELAY_USERNAME='mailer'\nMAIL_RELAY_PASSWORD='mail-secret'\n",
        );
        write_private(
            &root.join("selfhost.env.notification.env"),
            "PORTAL_NOTIFICATION_SERVICE_KEY='service-secret'\nPORTAL_NOTIFICATION_SMTP_USERNAME='mailer'\nPORTAL_NOTIFICATION_SMTP_PASSWORD='mail-secret'\nPORTAL_NOTIFICATION_SMTP_PORT='2526'\nPORTAL_NOTIFICATION_MAIL_ENABLED='false'\n",
        );
        let (db, key) = load(tmp.path(), true).unwrap();
        assert_eq!(&*db, "db-secret");
        assert_eq!(&*key, "service-secret");
        let path = root.join("selfhost.env.notification.env");
        let correct = fs::read_to_string(&path).unwrap();
        for field in ["service-secret", "mailer", "mail-secret", "2526", "false"] {
            write_private(&path, &correct.replace(field, "wrong-secret"));
            let Err(reason) = load(tmp.path(), true) else {
                panic!("unexpected success")
            };
            assert!(!reason.contains("secret"));
        }
    }

    #[test]
    fn rejects_duplicate_and_malformed_lines_without_echoing_values() {
        let (tmp, root) = fixture();
        write_private(
            &root.join("selfhost.env"),
            "POSTGRES_PASSWORD='one'\nPOSTGRES_PASSWORD='two'\nSERVICE_ROLE_KEY='secret'\n",
        );
        assert!(load(tmp.path(), false).is_err());
        write_private(&root.join("selfhost.env"), "bad line with secret\n");
        let error = match load(tmp.path(), false) {
            Ok(_) => panic!("malformed environment unexpectedly accepted"),
            Err(error) => error,
        };
        assert!(!error.contains("secret"));
    }

    #[test]
    fn refuses_symlink_files() {
        use std::os::unix::fs::symlink;
        let (tmp, root) = fixture();
        let target = tmp.path().join("outside");
        write_private(&target, "POSTGRES_PASSWORD='x'\nSERVICE_ROLE_KEY='y'\n");
        symlink(&target, root.join("selfhost.env")).unwrap();
        assert!(load(tmp.path(), false).is_err());
    }
}
