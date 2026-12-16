//! Runtime validation for the Linux offboarding operator. Pin each directory
//! before descending, including the parents of the supplied installation root.
use super::{invalid, uid};
use luminovia_backend::identifiers::canonical_uuid;
use serde::Deserialize;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::Path,
};
use zeroize::Zeroizing;

fn child(dir: &File, name: &str) -> String {
    format!("/proc/self/fd/{}/{name}", dir.as_raw_fd())
}

fn directory(dir: &File, name: &str, private: bool) -> io::Result<File> {
    let fd = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_PATH)
        .open(child(dir, name))?;
    if private && fd.metadata()?.mode() & 0o077 != 0 {
        return Err(invalid());
    }
    Ok(fd)
}

fn root_directory(root: &Path) -> io::Result<File> {
    let path = root
        .to_str()
        .and_then(|v| v.strip_prefix('/'))
        .ok_or_else(invalid)?;
    let mut dir = File::open("/")?;
    let mut names = path.split('/').peekable();
    while let Some(name) = names.next() {
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(invalid());
        }
        dir = directory(&dir, name, names.peek().is_none())?;
    }
    Ok(dir)
}

fn regular(dir: &File, name: &str, private: bool) -> io::Result<File> {
    // O_PATH avoids opening a FIFO or device before checking its type.
    let fd = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
        .open(child(dir, name))?;
    let info = fd.metadata()?;
    if !info.is_file() || info.nlink() != 1 || (private && info.mode() & 0o077 != 0) {
        return Err(invalid());
    }
    Ok(fd)
}

fn read(dir: &File, name: &str, private: bool) -> io::Result<Zeroizing<String>> {
    const LIMIT: u64 = 1024 * 1024;
    let fd = regular(dir, name, private)?;
    let mut value = Zeroizing::new(String::new());
    File::open(format!("/proc/self/fd/{}", fd.as_raw_fd()))?
        .take(LIMIT + 1)
        .read_to_string(&mut value)?;
    if value.len() as u64 > LIMIT {
        return Err(invalid());
    }
    Ok(value)
}

/// Release the lock at the end of the critical section, even when a
/// concurrently spawned child still holds a duplicate until exec.
pub(super) struct RuntimeLock(File);

impl Drop for RuntimeLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(super) fn lock(root: &Path) -> io::Result<RuntimeLock> {
    let dir = root_directory(root)?;
    let fd = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .mode(0o600)
        .open(child(&dir, ".recovery.lock"))?;
    let info = fd.metadata()?;
    if !info.is_file() || info.nlink() != 1 || info.uid() != uid()? {
        return Err(invalid());
    }
    fd.try_lock().map_err(|_| invalid())?;
    Ok(RuntimeLock(fd))
}

#[derive(Deserialize)]
struct Identity {
    version: u8,
    installation_id: String,
    edition: String,
    compose_project: String,
    backend_network: String,
    data_directory: String,
    backup_directory: String,
    browser_directory: String,
}

#[derive(Deserialize)]
struct Receipt {
    version: u8,
    state: String,
    release: Release,
}

#[derive(Deserialize)]
struct Release {
    installation_id: String,
    edition: String,
    source_revision: String,
}

fn environment(env: &str, identity: &Identity) -> io::Result<()> {
    let mut expected = std::collections::BTreeMap::from([
        ("COMPOSE_PROJECT_NAME", identity.compose_project.as_str()),
        ("ACADEMY_INSTALLATION_ID", identity.installation_id.as_str()),
        ("ACADEMY_EDITION", identity.edition.as_str()),
        ("PORTAL_DATA_DIR", identity.data_directory.as_str()),
        ("PORTAL_WWW_DIR", identity.browser_directory.as_str()),
        ("PORTAL_BACKEND_NETWORK", identity.backend_network.as_str()),
        ("POSTGRES_DB", "postgres"),
    ]);
    for line in env.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if let Some(target) = expected.get_mut(key) {
            let value = value
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
                .unwrap_or(value);
            if target.is_empty() || *target != value {
                return Err(invalid());
            }
            *target = "";
        }
    }
    if expected.values().any(|v| !v.is_empty()) {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn check(root: &Path, id: &str, release: &str) -> io::Result<String> {
    if !canonical_uuid(id)
        || release.len() != 40
        || !release
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(invalid());
    }
    let dir = root_directory(root)?;
    directory(&dir, "backups", true)?;
    let browser = directory(&dir, "browser", true)?;
    let data = directory(&dir, "data", true)?;
    regular(&dir, "runtime.env.public.env", true)?;
    regular(&dir, "runtime.env.notification.env", true)?;
    let identity: Identity =
        serde_json::from_str(&read(&dir, "installation.json", true)?).map_err(|_| invalid())?;
    let receipt: Receipt =
        serde_json::from_str(&read(&browser, "release.json", true)?).map_err(|_| invalid())?;
    let project = format!("academy-{}", id.replace('-', ""));
    let base = root.to_str().ok_or_else(invalid)?;
    if identity.version != 1
        || identity.installation_id != id
        || !matches!(
            identity.edition.as_str(),
            "customer-managed" | "customer-self-hosted"
        )
        || identity.compose_project != project
        || identity.backend_network != format!("{project}-backend")
        || identity.data_directory != format!("{base}/data")
        || identity.browser_directory != format!("{base}/browser")
        || identity.backup_directory != format!("{base}/backups")
        || receipt.version != 1
        || receipt.state != "browser-staged"
        || receipt.release.installation_id != id
        || receipt.release.edition != identity.edition
        || receipt.release.source_revision != release
    {
        return Err(invalid());
    }
    environment(&read(&dir, "runtime.env", true)?, &identity)?;
    let postgres = directory(&data, "postgres", false)?;
    directory(&data, "storage", false)?;
    if read(&postgres, "PG_VERSION", false)?.trim_ascii() != "17" {
        return Err(invalid());
    }
    Ok(identity.edition)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    const ID: &str = "12345678-1234-4123-a123-123456789abc";
    const REV: &str = "0123456789abcdef0123456789abcdef01234567";

    fn runtime() -> io::Result<tempfile::TempDir> {
        let temp = tempfile::Builder::new()
            .prefix("academy-")
            .tempdir_in("/tmp")?;
        let root = temp.path();
        for path in [
            "",
            "browser",
            "data",
            "data/postgres",
            "data/storage",
            "backups",
        ] {
            let path = root.join(path);
            fs::create_dir_all(&path)?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
        let private = |name: &str, content: String| -> io::Result<()> {
            fs::write(root.join(name), content)?;
            fs::set_permissions(root.join(name), fs::Permissions::from_mode(0o600))
        };
        let project = format!("academy-{}", ID.replace('-', ""));
        let edition = "customer-managed";
        private(
            "installation.json",
            json!({
               "version":1,"installation_id":ID,"edition":edition,"compose_project":project,
               "backend_network":format!("{project}-backend"),"data_directory":root.join("data"),
               "browser_directory":root.join("browser"),"backup_directory":root.join("backups")
            })
            .to_string(),
        )?;
        private(
            "browser/release.json",
            json!({
                "version":1,"state":"browser-staged","release":{
                    "installation_id":ID,"source_revision":REV,"edition":edition
                }
            })
            .to_string(),
        )?;
        private("runtime.env.public.env", String::new())?;
        private("runtime.env.notification.env", String::new())?;
        let base = root.display();
        private(
            "runtime.env",
            format!(
                "COMPOSE_PROJECT_NAME='{project}'\nACADEMY_INSTALLATION_ID={ID}\nACADEMY_EDITION={edition}\nPORTAL_DATA_DIR={base}/data\nPORTAL_WWW_DIR={base}/browser\nPORTAL_BACKEND_NETWORK={project}-backend\nPOSTGRES_DB=postgres\n"
            ),
        )?;
        fs::write(root.join("data/postgres/PG_VERSION"), "17\n")?;
        fs::write(root.join("data/postgres/postmaster.pid"), "123\n")?;
        Ok(temp)
    }

    #[test]
    fn online_export_requires_exact_receipt_and_unique_environment() -> io::Result<()> {
        let temp = runtime()?;
        let root = temp.path();
        assert_eq!(check(root, ID, REV)?, "customer-managed");
        assert!(check(root, ID, &"f".repeat(40)).is_err());
        assert!(check(root, &ID.to_uppercase(), REV).is_err());
        let path = root.join("runtime.env");
        let value = fs::read_to_string(&path)?;
        fs::write(path, format!("{value}POSTGRES_DB=postgres\n"))?;
        assert!(check(root, ID, REV).is_err());
        Ok(())
    }

    #[test]
    fn rejects_linked_or_exposed_inputs() -> io::Result<()> {
        let temp = runtime()?;
        let root = temp.path();
        let link = root.join("linked");
        symlink(root, &link)?;
        assert!(lock(&link).is_err());
        assert!(lock(&root.join("..")).is_err());
        fs::hard_link(root.join("installation.json"), root.join("alias"))?;
        assert!(check(root, ID, REV).is_err());
        fs::remove_file(root.join("alias"))?;
        fs::set_permissions(root.join("backups"), fs::Permissions::from_mode(0o755))?;
        assert!(check(root, ID, REV).is_err());
        Ok(())
    }

    #[test]
    fn lock_is_exclusive_until_drop() -> io::Result<()> {
        let temp = runtime()?;
        let dir = temp.path();
        let guard = lock(dir)?;
        assert!(lock(dir).is_err());
        let duplicate = guard.0.try_clone()?;
        drop(guard);
        let next = lock(dir)?;
        drop(duplicate);
        assert!(lock(dir).is_err());
        drop(next);
        fs::remove_file(dir.join(".recovery.lock"))?;
        symlink(dir.join("runtime.env"), dir.join(".recovery.lock"))?;
        assert!(lock(dir).is_err());
        Ok(())
    }
}
