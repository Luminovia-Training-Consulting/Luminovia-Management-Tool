//! One local dispatcher per worker socket directory. Use the existing
//! systemd-owned directory so no writable state or stale PID file is needed.
use std::{
    fs::{self, File, Metadata},
    io,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

pub(super) struct DispatchOwner<'a> {
    directory: &'a Path,
    worker_uid: u32,
    _lock: File,
    identity: (u64, u64),
}

impl<'a> DispatchOwner<'a> {
    pub(super) fn acquire(socket: &'a Path, worker_uid: u32) -> io::Result<Self> {
        let directory = socket.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let lock = File::options()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(directory)?;
        let meta = lock.metadata()?;
        if !trusted(&meta, worker_uid) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        lock.try_lock()?;
        Ok(Self {
            directory,
            worker_uid,
            _lock: lock,
            identity: (meta.dev(), meta.ino()),
        })
    }

    // A worker restart may replace RuntimeDirectory. A lock on its old inode
    // must not authorize the old process to acquire another delivery lease.
    pub(super) fn current(&self) -> bool {
        fs::symlink_metadata(self.directory).is_ok_and(|meta| {
            trusted(&meta, self.worker_uid) && (meta.dev(), meta.ino()) == self.identity
        })
    }
}

fn trusted(meta: &Metadata, worker_uid: u32) -> bool {
    meta.is_dir() && meta.uid() == worker_uid && meta.mode() & 0o027 == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    fn runtime(dir: &Path) -> u32 {
        fs::create_dir(dir).unwrap();
        fs::set_permissions(dir, fs::Permissions::from_mode(0o750)).unwrap();
        dir.metadata().unwrap().uid()
    }

    #[test]
    fn exclusive_until_drop_without_creating_queue_files() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("worker");
        let uid = runtime(&dir);
        let socket = dir.join("webhook.sock");
        let first = DispatchOwner::acquire(&socket, uid).unwrap();
        assert!(first.current());
        assert_eq!(
            DispatchOwner::acquire(&socket, uid).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(fs::read_dir(&dir).unwrap().next().is_none());
        drop(first);
        assert!(DispatchOwner::acquire(&socket, uid).unwrap().current());
    }

    #[test]
    fn only_the_new_dispatcher_can_poll_after_runtime_directory_replacement() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("worker");
        let uid = runtime(&dir);
        let socket = dir.join("webhook.sock");
        let old = DispatchOwner::acquire(&socket, uid).unwrap();
        fs::rename(&dir, root.path().join("retired")).unwrap();
        assert!(!old.current());
        runtime(&dir);
        let new = DispatchOwner::acquire(&socket, uid).unwrap();
        assert!(new.current());
        assert!(!old.current());
    }

    #[test]
    fn untrusted_or_redirected_runtime_paths_fail_closed() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("worker");
        let uid = runtime(&dir);
        let socket = dir.join("webhook.sock");
        assert!(DispatchOwner::acquire(&socket, uid.wrapping_add(1)).is_err());
        let alias = root.path().join("alias");
        symlink(&dir, &alias).unwrap();
        assert!(DispatchOwner::acquire(&alias.join("webhook.sock"), uid).is_err());
        let owner = DispatchOwner::acquire(&socket, uid).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o770)).unwrap();
        assert!(!owner.current());
        drop(owner);
        assert!(DispatchOwner::acquire(&socket, uid).is_err());
    }
}
