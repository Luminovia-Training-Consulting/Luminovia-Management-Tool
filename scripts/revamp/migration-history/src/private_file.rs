//! Shared descriptor checks for untrusted recovery inputs.
use std::{
    fs::{self, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
};
use zeroize::Zeroizing;
fn failure() -> String {
    "invalid private recovery file".into()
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
fn open(path: &Path) -> Result<fs::File, String> {
    no_symlink_components(path)?;
    let before = fs::symlink_metadata(path).map_err(|_| failure())?;
    if !owned_private(&before) {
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
    let file = options.open(path).map_err(|_| failure())?;
    let opened = file.metadata().map_err(|_| failure())?;
    if !owned_private(&opened) || !same_file(&before, &opened) {
        return Err(failure());
    }
    Ok(file)
}

pub(crate) fn open_private(path: &Path) -> std::io::Result<fs::File> {
    open(path).map_err(std::io::Error::other)
}

pub(crate) fn text(path: &Path, limit: u64) -> Result<Zeroizing<String>, String> {
    let mut file = open(path)?;
    let opened = file.metadata().map_err(|_| failure())?;
    if opened.len() > limit {
        return Err(failure());
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(opened.len() as usize));
    file.by_ref()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| failure())?;
    if bytes.len() as u64 > limit {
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
pub(crate) fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
        && a.len() == b.len()
}

#[cfg(not(unix))]
pub(crate) fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}
