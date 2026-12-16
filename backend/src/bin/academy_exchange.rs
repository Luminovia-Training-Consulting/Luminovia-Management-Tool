//! Publish a verified Academy browser tree with one Linux directory exchange.
//! The installer keeps the same open lock description across process boundaries.
use rustix::fs::{FlockOperation, RenameFlags, flock, renameat_with};
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

fn invalid() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

fn private(info: &Metadata) -> bool {
    info.uid() == rustix::process::geteuid().as_raw() && info.mode() & 0o077 == 0
}

fn directory(path: &Path) -> io::Result<File> {
    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?;
    if !private(&dir.metadata()?) {
        return Err(invalid());
    }
    Ok(dir)
}

pub fn publish(stage: &Path) -> io::Result<()> {
    // Inspect the inherited descriptor before opening anything that could reuse it.
    let inherited = std::fs::metadata("/proc/self/fd/0")?;
    let root = stage.parent().ok_or_else(invalid)?;
    let name = stage
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(invalid)?;
    let suffix = name
        .strip_prefix(".browser-previous-")
        .ok_or_else(invalid)?;
    if !root.is_absolute()
        || root.canonicalize()? != root
        || suffix.len() != 6
        || !suffix.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(invalid());
    }
    let dir = directory(root)?;
    let fd = dir.as_raw_fd();
    let pinned = std::path::PathBuf::from(format!("/proc/self/fd/{fd}"));
    let owner = pinned
        .join(".browser-maintenance.owner")
        .symlink_metadata()?;
    if !private(&owner)
        || !owner.is_file()
        || owner.nlink() != 1
        || (owner.dev(), owner.ino()) != (inherited.dev(), inherited.ino())
        || pinned.join(".browser-upgrade-lock").read_link()?
            != Path::new(".browser-maintenance.owner")
    {
        return Err(invalid());
    }
    flock(io::stdin(), FlockOperation::NonBlockingLockExclusive)?;
    directory(&pinned.join("browser"))?;
    directory(&pinned.join(name))?;
    renameat_with(&dir, name, &dir, "browser", RenameFlags::EXCHANGE)?;
    Ok(())
}
