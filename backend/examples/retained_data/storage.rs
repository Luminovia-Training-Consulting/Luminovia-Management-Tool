//! Compare quiescent Linux snapshots. Descend via pinned directories rather
//! than resolving a previously inspected path again for each object.
#[cfg(unix)]
mod unix {
    use super::super::{Fingerprint, MAX_ITEMS, Result, field};
    use sha2::{Digest, Sha256};
    use std::{
        fs::{self, File, Metadata, OpenOptions, ReadDir},
        io::Read,
        os::{
            fd::AsRawFd,
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
        path::{Component, Path, PathBuf},
    };

    const CHANGED: &str = "storage changed during scan";

    fn descriptor(file: &File) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
    }

    // Open without reading a device or waiting for a FIFO. With O_PATH,
    // O_NOFOLLOW pins a symlink itself, so always check the type afterwards.
    fn pin(path: &Path) -> Result<File> {
        Ok(OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(path)?)
    }

    fn directory(path: &Path) -> Result<File> {
        let mut dir = pin(Path::new(if path.is_absolute() { "/" } else { "." }))?;
        for component in path.components() {
            if matches!(component, Component::RootDir | Component::CurDir) {
                continue;
            }
            dir = pin(&descriptor(&dir).join(component.as_os_str()))?;
            if !dir.metadata()?.is_dir() {
                return Err("invalid storage directory".into());
            }
        }
        Ok(dir)
    }

    // Identity and change times are only compared within a single scan. Neither
    // inode numbers nor timestamps must match across different installations.
    #[derive(PartialEq, Eq)]
    struct Stamp([u64; 8]);

    impl From<&Metadata> for Stamp {
        fn from(m: &Metadata) -> Self {
            Self([
                m.dev(),
                m.ino(),
                m.mode() as u64,
                m.len(),
                m.mtime() as u64,
                m.mtime_nsec() as u64,
                m.ctime() as u64,
                m.ctime_nsec() as u64,
            ])
        }
    }

    struct Folder {
        entries: ReadDir,
        handle: File,
        initial: Stamp,
    }

    impl Folder {
        fn new(handle: File, initial: Stamp) -> Result<Self> {
            Ok(Self {
                entries: fs::read_dir(descriptor(&handle))?,
                handle,
                initial,
            })
        }
    }

    fn walk(
        root: &Path,
        mut visit: impl FnMut(&Path, &File, &Metadata) -> Result<()>,
    ) -> Result<()> {
        let dir = directory(root)?;
        let root_meta = dir.metadata()?;
        let mut relative = PathBuf::new();
        visit(&relative, &dir, &root_meta)?;
        let mut stack = vec![Folder::new(dir, Stamp::from(&root_meta))?];
        let mut seen = 0;
        while let Some(parent) = stack.last_mut() {
            let Some(entry) = parent.entries.next().transpose()? else {
                if Stamp::from(&parent.handle.metadata()?) != parent.initial {
                    return Err(CHANGED.into());
                }
                stack.pop();
                relative.pop();
                continue;
            };
            seen += 1;
            if seen > MAX_ITEMS {
                return Err("storage limit exceeded".into());
            }
            let handle = pin(&entry.path())?;
            let meta = handle.metadata()?;
            if !meta.is_file() && !meta.is_dir() {
                return Err("unexpected storage entry".into());
            }
            relative.push(entry.file_name());
            visit(&relative, &handle, &meta)?;
            if meta.is_dir() {
                stack.push(Folder::new(handle, Stamp::from(&meta))?);
            } else {
                relative.pop();
            }
        }
        if Stamp::from(&directory(root)?.metadata()?) != Stamp::from(&root_meta) {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    fn content(
        path: &Path,
        pinned: &File,
        before: &Metadata,
        buffer: &mut [u8],
    ) -> Result<Fingerprint> {
        let mut hash = Sha256::new();
        field(&mut hash, Some(path.as_os_str().as_encoded_bytes()));
        // Bound the read even if another writer keeps appending.
        let mut input = File::open(descriptor(pinned))?.take(before.len().saturating_add(1));
        loop {
            let n = input.read(buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        if input.limit() != 1 || Stamp::from(&pinned.metadata()?) != Stamp::from(before) {
            return Err(CHANGED.into());
        }
        Ok(hash.finalize().into())
    }

    fn fingerprint(path: &Path, meta: &Metadata) -> Fingerprint {
        let mut hash = Sha256::new();
        field(&mut hash, Some(path.as_os_str().as_encoded_bytes()));
        for word in Stamp::from(meta).0 {
            hash.update(word.to_be_bytes());
        }
        hash.finalize().into()
    }

    // A write to an already hashed file does not change its parent's mtime.
    // Revisit metadata only, without depending on directory enumeration order.
    fn verify(root: &Path, stamps: &mut [Fingerprint]) -> Result<()> {
        stamps.sort_unstable();
        let mut count = 0;
        walk(root, |path, _, meta| {
            if stamps.binary_search(&fingerprint(path, meta)).is_err() {
                return Err(CHANGED.into());
            }
            count += 1;
            Ok(())
        })?;
        if count != stamps.len() {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    pub(in super::super) fn storage(root: &Path) -> Result<Vec<Fingerprint>> {
        let mut files = vec![];
        let mut stamps = vec![];
        let mut buffer = vec![0; 128 * 1024];
        walk(root, |path, handle, meta| {
            stamps.push(fingerprint(path, meta));
            if meta.is_file() {
                files.push(content(path, handle, meta, &mut buffer)?);
            }
            Ok(())
        })?;
        verify(root, &mut stamps)?;
        files.sort_unstable();
        Ok(files)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::unix::{fs::symlink, net::UnixListener};

        #[test]
        fn refuses_linked_ancestors_and_special_entries() {
            let temp = tempfile::tempdir().unwrap();
            let base = temp.path();
            fs::create_dir_all(base.join("real/nested")).unwrap();
            symlink("real", base.join("alias")).unwrap();
            assert!(storage(&base.join("alias")).is_err());
            assert!(storage(&base.join("alias/nested")).is_err());
            let _socket = UnixListener::bind(base.join("real/nested/socket")).unwrap();
            assert!(storage(&base.join("real")).is_err());
        }

        #[test]
        fn pinned_reader_never_follows_a_replacement() {
            let temp = tempfile::tempdir().unwrap();
            let file = temp.path().join("object");
            fs::write(&file, b"old").unwrap();
            let pinned = pin(&file).unwrap();
            let initial = pinned.metadata().unwrap();
            fs::rename(&file, temp.path().join("moved")).unwrap();
            fs::write(&file, b"new").unwrap();
            assert_eq!(fs::read(descriptor(&pinned)).unwrap(), b"old");
            assert_ne!(initial.ino(), fs::metadata(file).unwrap().ino());
        }

        #[test]
        fn rejects_directory_replacement_during_traversal() {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("root");
            fs::create_dir_all(root.join("child")).unwrap();
            let result = walk(&root, |path, _, _| {
                if path == Path::new("child") {
                    fs::rename(&root, temp.path().join("old"))?;
                    fs::create_dir_all(root.join("child"))?;
                }
                Ok(())
            });
            assert!(result.is_err());
        }

        #[test]
        fn second_pass_rejects_late_changes_but_cross_installation_hashes_ignore_metadata() {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path();
            let file = root.join("object");
            fs::write(&file, b"data").unwrap();
            let first = storage(root).unwrap();
            let mut stamps = Vec::new();
            walk(root, |path, _, meta| {
                stamps.push(fingerprint(path, meta));
                Ok(())
            })
            .unwrap();
            fs::write(&file, b"changed").unwrap();
            assert!(verify(root, &mut stamps).is_err());
            fs::remove_file(&file).unwrap();
            fs::write(&file, b"data").unwrap();
            assert_eq!(first, storage(root).unwrap());
        }
    }
}

#[cfg(unix)]
pub(super) use unix::storage;

#[cfg(not(unix))]
pub(super) fn storage(_root: &std::path::Path) -> super::Result<Vec<super::Fingerprint>> {
    Err("retained_data storage comparison requires Unix".into())
}
