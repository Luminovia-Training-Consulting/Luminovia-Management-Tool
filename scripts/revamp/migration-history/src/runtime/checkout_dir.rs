//! Descriptor-relative access shared by database, Rust and Edge input selection.
use super::invalid;
pub(super) use platform::*;
use std::{fs::File, io, path::Path};
#[cfg(unix)]
mod platform {
    use super::*;
    use rustix::fd::OwnedFd;
    use rustix::fs::{Dir, Mode, OFlags, open, openat};
    use std::path::Component;
    pub(in super::super) type Directory = OwnedFd;
    const READ_FLAGS: OFlags = OFlags::RDONLY
        .union(OFlags::CLOEXEC)
        .union(OFlags::NOFOLLOW)
        .union(OFlags::NONBLOCK);

    pub(in super::super) fn open_directory(root: &Path, relative: &str) -> io::Result<OwnedFd> {
        let mut components = root.components();
        if components.next() != Some(Component::RootDir) {
            return Err(invalid());
        }
        let directory_flags = READ_FLAGS | OFlags::DIRECTORY;
        let mut directory = open("/", directory_flags, Mode::empty())?;
        for component in components.chain(Path::new(relative).components()) {
            let Component::Normal(name) = component else {
                return Err(invalid());
            };
            directory = openat(&directory, name, directory_flags, Mode::empty())?;
        }
        Ok(directory)
    }

    pub(in super::super) fn child(directory: &Directory, name: &str) -> io::Result<Directory> {
        Ok(openat(
            directory,
            name,
            READ_FLAGS | OFlags::DIRECTORY,
            Mode::empty(),
        )?)
    }
    pub(in super::super) fn file(directory: &Directory, name: &str) -> io::Result<File> {
        Ok(openat(directory, name, READ_FLAGS, Mode::empty())?.into())
    }
    pub(in super::super) fn entries(
        directory: &OwnedFd,
        mut visit: impl FnMut(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        for entry in Dir::read_from(directory)? {
            let entry = entry?;
            let name = entry.file_name().to_str().map_err(|_| invalid())?;
            if name != "." && name != ".." {
                visit(name)?;
            }
        }
        Ok(())
    }
}

#[cfg(not(unix))]
mod platform {
    use super::*;
    use std::path::PathBuf;
    pub(in super::super) type Directory = PathBuf;
    pub(in super::super) fn open_directory(root: &Path, relative: &str) -> io::Result<Directory> {
        if !root.is_absolute() || !root.symlink_metadata()?.is_dir() {
            return Err(invalid());
        }
        relative
            .trim_end_matches('/')
            .split('/')
            .try_fold(root.to_owned(), |dir, name| child(&dir, name))
    }
    pub(in super::super) fn child(directory: &Directory, name: &str) -> io::Result<Directory> {
        let path = directory.join(name);
        if !path.symlink_metadata()?.is_dir() {
            return Err(invalid());
        }
        Ok(path)
    }
    pub(in super::super) fn file(directory: &Directory, name: &str) -> io::Result<File> {
        let path = directory.join(name);
        if !path.symlink_metadata()?.is_file() {
            return Err(invalid());
        }
        File::open(path)
    }
    pub(in super::super) fn entries(
        directory: &Directory,
        mut visit: impl FnMut(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        for entry in directory.read_dir()? {
            visit(entry?.file_name().to_str().ok_or_else(invalid)?)?;
        }
        Ok(())
    }
}

pub(super) fn read_bounded(directory: &Directory, name: &str, limit: u64) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let file = file(directory, name)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > limit {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid());
    }
    Ok(bytes)
}
