use std::{
    env, fs,
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::PathBuf,
};
use zeroize::Zeroizing;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid credential file")
}

/// Loads a secret from a private file in trusted directories.
pub(crate) fn secret(name: &str, max: usize, uid: u32) -> io::Result<Zeroizing<String>> {
    if max == 0 || uid == 0 {
        return Err(invalid());
    }
    let path = PathBuf::from(env::var_os(name).ok_or_else(invalid)?);
    if !path.is_absolute() {
        return Err(invalid());
    }
    let mut parent = PathBuf::from("/");
    for component in path.parent().ok_or_else(invalid)?.components().skip(1) {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err(invalid());
        }
        parent.push(component);
        let meta = fs::symlink_metadata(&parent).map_err(|_| invalid())?;
        if !meta.is_dir() || (meta.uid() != 0 && meta.uid() != uid) || meta.mode() & 0o7022 != 0 {
            return Err(invalid());
        }
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| invalid())?;
    let meta = file.metadata().map_err(|_| invalid())?;
    if !meta.is_file()
        || meta.uid() != uid
        || meta.nlink() != 1
        || meta.mode() & 0o7777 != 0o600
        || meta.len() == 0
        || meta.len() > max.saturating_add(1) as u64
    {
        return Err(invalid());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(max.saturating_add(2) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid())?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.is_empty()
        || bytes.len() > max
        || bytes.contains(&0)
        || bytes.contains(&b'\n')
        || bytes.contains(&b'\r')
    {
        return Err(invalid());
    }
    let value = std::str::from_utf8(&bytes).map_err(|_| invalid())?;
    Ok(Zeroizing::new(value.to_owned()))
}
