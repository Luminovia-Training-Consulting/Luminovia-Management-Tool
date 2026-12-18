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
                if key != "PORTAL_NOTIFICATION_MAIL_ENABLED" && settings.get(&key) != Some(&value) {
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
