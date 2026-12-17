use rustix::{
    fd::OwnedFd,
    fs::{
        self, AtFlags, Dir, FileType, Mode, OFlags, fchmod, fchown, fgetxattr_query, fstat,
        mkdirat, open, openat, statat,
    },
    io::Errno,
    process::{Gid, Uid},
};
use std::{collections::BTreeSet, fs::File, io, os::fd::AsFd};

const GATE: &str = "luminovia-postgres";
const SOCKETS: &str = "socket";
const SOCKET: &str = ".s.PGSQL.5432";
const LOCK: &str = ".s.PGSQL.5432.lock";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Phase {
    Prepare,
    Verify,
    Check,
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

fn file(fd: OwnedFd) -> File {
    File::from(fd)
}

fn open_dir_at<F: AsFd>(parent: F, name: &str) -> io::Result<File> {
    Ok(file(openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?))
}

fn check_acl<F: AsFd>(fd: F) -> io::Result<()> {
    for name in ["system.posix_acl_access", "system.posix_acl_default"] {
        match fgetxattr_query(&fd, name) {
            Ok(_) => return Err(invalid()),
            Err(error) if error == Errno::NODATA => (),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn directory_owner<F: AsFd>(fd: F, uid: u32, gid: u32, mode: u32) -> io::Result<fs::Stat> {
    let stat = fstat(&fd)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::Directory
        || stat.st_uid != uid
        || stat.st_gid != gid
        || stat.st_mode & 0o7777 != mode
    {
        return Err(invalid());
    }
    check_acl(fd)?;
    Ok(stat)
}

fn runtime_fd() -> io::Result<File> {
    let root = file(open(
        "/",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let run = open_dir_at(root, "run")?;
    let info = fstat(&run)?;
    if FileType::from_raw_mode(info.st_mode) != FileType::Directory
        || info.st_uid != 0
        || info.st_mode & 0o022 != 0
    {
        return Err(invalid());
    }
    Ok(run)
}

pub(super) fn runtime_root() -> io::Result<()> {
    let run = runtime_fd()?;
    drop(run);
    Ok(())
}

fn entries<F: AsFd>(dir: &F) -> io::Result<BTreeSet<Vec<u8>>> {
    let mut stream = Dir::read_from(dir)?;
    let mut names = BTreeSet::new();
    for entry in &mut stream {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name == b"." || name == b".." {
            continue;
        }
        names.insert(name.to_vec());
        if names.len() > 2 {
            return Err(invalid());
        }
    }
    Ok(names)
}

fn created_directory<F: AsFd>(
    parent: F,
    name: &str,
    uid: u32,
    gid: u32,
    mode: u32,
) -> io::Result<File> {
    mkdirat(&parent, name, Mode::from_bits_truncate(0o700))?;
    let dir = open_dir_at(&parent, name)?;
    fchown(&dir, Some(Uid::from_raw(uid)), Some(Gid::from_raw(gid)))?;
    fchmod(&dir, Mode::from_bits_truncate(mode))?;
    directory_owner(&dir, uid, gid, mode)?;
    Ok(dir)
}

fn prepare(run: &File, uid: u32, gid: u32) -> io::Result<()> {
    // mkdirat fails if any entry already exists; existing directories are
    // never repaired, chmodded or removed.
    let gate = created_directory(run, GATE, 0, gid, 0o700)?;
    let sockets = created_directory(&gate, SOCKETS, uid, gid, 0o2710)?;
    if !entries(&sockets)?.is_empty() {
        return Err(invalid());
    }
    Ok(())
}

fn expanded(run: &File, phase: Phase, uid: u32, gid: u32) -> io::Result<(u64, u64)> {
    let gate = open_dir_at(run, GATE)?;
    let gate_mode = if phase == Phase::Check { 0o710 } else { 0o700 };
    directory_owner(&gate, 0, gid, gate_mode)?;
    let sockets = open_dir_at(&gate, SOCKETS)?;
    directory_owner(&sockets, uid, gid, 0o2710)?;
    let names = entries(&sockets)?;
    if names != BTreeSet::from([SOCKET.as_bytes().to_vec(), LOCK.as_bytes().to_vec()]) {
        return Err(invalid());
    }
    let socket = statat(&sockets, SOCKET, AtFlags::SYMLINK_NOFOLLOW)?;
    if FileType::from_raw_mode(socket.st_mode) != FileType::Socket
        || socket.st_uid != uid
        || socket.st_gid != gid
        || socket.st_mode & 0o020 == 0
    {
        return Err(invalid());
    }
    let lock = statat(&sockets, LOCK, AtFlags::SYMLINK_NOFOLLOW)?;
    if FileType::from_raw_mode(lock.st_mode) != FileType::RegularFile
        || lock.st_uid != uid
        || lock.st_mode & 0o077 != 0
    {
        return Err(invalid());
    }
    Ok((socket.st_dev, socket.st_ino))
}

fn check_at(run: &File, phase: Phase, uid: u32, gid: u32) -> io::Result<Option<(u64, u64)>> {
    let run_stat = fstat(run)?;
    if FileType::from_raw_mode(run_stat.st_mode) != FileType::Directory
        || run_stat.st_uid != 0
        || run_stat.st_mode & 0o022 != 0
    {
        return Err(invalid());
    }
    if phase == Phase::Prepare {
        prepare(run, uid, gid)?;
        Ok(None)
    } else {
        expanded(run, phase, uid, gid).map(Some)
    }
}

pub(super) fn check(phase: Phase, uid: u32, gid: u32) -> io::Result<Option<(u64, u64)>> {
    let run = runtime_fd()?;
    check_at(&run, phase, uid, gid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs as stdfs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    #[test]
    fn prepare_creates_only_missing_gate_entries_with_exact_modes() {
        let temp = tempfile::tempdir().unwrap();
        let run = stdfs::File::open(temp.path()).unwrap();
        let uid = rustix::process::geteuid().as_raw();
        let gid = rustix::process::getegid().as_raw();
        // The helper deliberately uses root ownership, so this full prepare
        // check is run only by the root-only deployment environment.
        if uid == 0 {
            assert_eq!(check_at(&run, Phase::Prepare, uid, gid).unwrap(), None);
            let gate = open_dir_at(&run, GATE).unwrap();
            assert_eq!(
                directory_owner(&gate, 0, gid, 0o700).unwrap().st_mode & 0o7777,
                0o700
            );
            let sockets = open_dir_at(&gate, SOCKETS).unwrap();
            assert_eq!(
                directory_owner(&sockets, uid, gid, 0o2710).unwrap().st_mode & 0o7777,
                0o2710
            );
        }
    }

    #[test]
    fn prepare_refuses_existing_gate_without_changing_it() {
        let temp = tempfile::tempdir().unwrap();
        stdfs::create_dir(temp.path().join(GATE)).unwrap();
        stdfs::set_permissions(temp.path().join(GATE), stdfs::Permissions::from_mode(0o750))
            .unwrap();
        let before = stdfs::symlink_metadata(temp.path().join(GATE))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;
        let run = stdfs::File::open(temp.path()).unwrap();
        let uid = rustix::process::geteuid().as_raw();
        let gid = rustix::process::getegid().as_raw();
        assert!(check_at(&run, Phase::Prepare, uid, gid).is_err());
        let after = stdfs::symlink_metadata(temp.path().join(GATE))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;
        assert_eq!(before, after);
    }

    #[test]
    fn descriptor_open_rejects_symlink_directories() {
        let temp = tempfile::tempdir().unwrap();
        stdfs::create_dir(temp.path().join("real")).unwrap();
        symlink(temp.path().join("real"), temp.path().join("alias")).unwrap();
        let parent = stdfs::File::open(temp.path()).unwrap();
        assert!(open_dir_at(&parent, "alias").is_err());
    }
}
