//! Read and verify the database bootstrap snapshot through open descriptors.
use super::{BOOTSTRAP, DATABASE, MIXED_ONLY, invalid};
use platform::{database_directory, entries};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read},
    path::Path,
};

// The largest pinned file is currently under 10 KiB. Bound even an
// unreviewed replacement before allocating or returning any content.
const MAX_SCRIPT_BYTES: u64 = 64 * 1024;

#[cfg(unix)]
mod platform {
    use super::*;
    use rustix::fd::OwnedFd;
    use rustix::fs::{Dir, Mode, OFlags, open, openat};
    use std::path::Component;
    pub(super) type Directory = OwnedFd;
    const READ_FLAGS: OFlags = OFlags::RDONLY
        .union(OFlags::CLOEXEC)
        .union(OFlags::NOFOLLOW)
        .union(OFlags::NONBLOCK);

    pub(super) fn database_directory(root: &Path) -> io::Result<OwnedFd> {
        let mut components = root.components();
        if components.next() != Some(Component::RootDir) {
            return Err(invalid());
        }
        let directory_flags = READ_FLAGS | OFlags::DIRECTORY;
        let mut directory = open("/", directory_flags, Mode::empty())?;
        for component in components.chain(Path::new(DATABASE).components()) {
            let Component::Normal(name) = component else {
                return Err(invalid());
            };
            directory = openat(&directory, name, directory_flags, Mode::empty())?;
        }
        Ok(directory)
    }

    pub(super) fn child(directory: &Directory, name: &str) -> io::Result<Directory> {
        Ok(openat(
            directory,
            name,
            READ_FLAGS | OFlags::DIRECTORY,
            Mode::empty(),
        )?)
    }
    pub(super) fn file(directory: &Directory, name: &str) -> io::Result<File> {
        Ok(openat(directory, name, READ_FLAGS, Mode::empty())?.into())
    }
    pub(super) fn entries(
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
    pub(super) type Directory = PathBuf;
    pub(super) fn database_directory(root: &Path) -> io::Result<Directory> {
        if !root.is_absolute() || !root.symlink_metadata()?.is_dir() {
            return Err(invalid());
        }
        DATABASE
            .trim_end_matches('/')
            .split('/')
            .try_fold(root.to_owned(), |dir, name| child(&dir, name))
    }
    pub(super) fn child(directory: &Directory, name: &str) -> io::Result<Directory> {
        let path = directory.join(name);
        if !path.symlink_metadata()?.is_dir() {
            return Err(invalid());
        }
        Ok(path)
    }
    pub(super) fn file(directory: &Directory, name: &str) -> io::Result<File> {
        let path = directory.join(name);
        if !path.symlink_metadata()?.is_file() {
            return Err(invalid());
        }
        File::open(path)
    }
    pub(super) fn entries(
        directory: &Directory,
        mut visit: impl FnMut(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        for entry in directory.read_dir()? {
            visit(entry?.file_name().to_str().ok_or_else(invalid)?)?;
        }
        Ok(())
    }
}
fn read_script(directory: &platform::Directory, name: &str, limit: u64) -> io::Result<Vec<u8>> {
    let file = platform::file(directory, name)?;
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

pub(super) fn load(root: &Path, standalone: bool) -> io::Result<BTreeMap<String, String>> {
    let directory = database_directory(root)?;
    let mut scripts = BTreeMap::new();
    entries(&directory, |name| {
        if name == "init" {
            let init = platform::child(&directory, name)?;
            return entries(&init, |seed| {
                if seed == "data.sql" && read_script(&init, seed, 0)?.is_empty() {
                    Ok(())
                } else {
                    Err(invalid())
                }
            });
        }
        let (_, expected) = BOOTSTRAP
            .iter()
            .find(|(file, _)| *file == name)
            .ok_or_else(invalid)?;
        let bytes = read_script(&directory, name, MAX_SCRIPT_BYTES)?;
        if migration_history::sha256(&bytes) != *expected {
            return Err(invalid());
        }
        if !standalone || !MIXED_ONLY.contains(&name) {
            let source = String::from_utf8(bytes).map_err(|_| invalid())?;
            if scripts
                .insert(format!("{DATABASE}{name}"), source)
                .is_some()
            {
                return Err(invalid());
            }
        }
        Ok(())
    })?;
    if scripts.len() != BOOTSTRAP.len() - if standalone { MIXED_ONLY.len() } else { 0 } {
        return Err(invalid());
    }
    Ok(scripts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};
    use tempfile::TempDir;

    fn fixture() -> (TempDir, PathBuf) {
        let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let db = temp.path().join(DATABASE);
        fs::create_dir_all(&db).unwrap();
        let repository = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .unwrap();
        for (file, _) in BOOTSTRAP {
            fs::copy(repository.join(DATABASE).join(file), db.join(file)).unwrap();
        }
        (temp, db)
    }

    #[test]
    fn exact_bootstrap_snapshots_and_legacy_empty_seed() {
        let (temp, db) = fixture();
        fs::create_dir(db.join("init")).unwrap();
        fs::write(db.join("init/data.sql"), []).unwrap();
        let mixed = load(temp.path(), false).unwrap();
        assert_eq!(mixed.len(), BOOTSTRAP.len());
        for (file, _) in BOOTSTRAP {
            assert_eq!(
                mixed[&format!("{DATABASE}{file}")],
                fs::read_to_string(db.join(file)).unwrap()
            );
        }
        let standalone = load(temp.path(), true).unwrap();
        for file in MIXED_ONLY {
            fs::remove_file(db.join(file)).unwrap();
        }
        assert_eq!(load(temp.path(), true).unwrap(), standalone);
        assert!(load(temp.path(), false).is_err());
    }

    #[test]
    fn rejects_tampering_and_extra_files() {
        let (temp, db) = fixture();
        fs::write(db.join("extra.sql"), b"").unwrap();
        assert!(load(temp.path(), true).is_err());
        fs::remove_file(db.join("extra.sql")).unwrap();
        let first = db.join(BOOTSTRAP[0].0);
        fs::write(&first, b"tampered").unwrap();
        assert!(load(temp.path(), false).is_err());
    }

    #[test]
    fn rejects_missing_required_files_and_nonempty_seeds() {
        let (temp, db) = fixture();
        for (file, _) in BOOTSTRAP {
            let path = db.join(file);
            let bytes = fs::read(&path).unwrap();
            fs::remove_file(&path).unwrap();
            assert!(load(temp.path(), false).is_err());
            assert_eq!(load(temp.path(), true).is_ok(), MIXED_ONLY.contains(file));
            fs::write(path, bytes).unwrap();
        }
        fs::create_dir(db.join("init")).unwrap();
        fs::write(db.join("init/data.sql"), b"x").unwrap();
        for standalone in [true, false] {
            assert!(load(temp.path(), standalone).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_linked_root_and_script() {
        use std::os::unix::fs::symlink;
        let (temp, db) = fixture();
        let alias = temp.path().join("alias");
        symlink(temp.path(), &alias).unwrap();
        assert!(load(&alias, false).is_err());
        let first = db.join(BOOTSTRAP[0].0);
        let source = fs::read(&first).unwrap();
        let target = temp.path().join("target");
        fs::write(&target, source).unwrap();
        fs::remove_file(&first).unwrap();
        symlink(&target, &first).unwrap();
        assert!(load(temp.path(), false).is_err());
    }
}
