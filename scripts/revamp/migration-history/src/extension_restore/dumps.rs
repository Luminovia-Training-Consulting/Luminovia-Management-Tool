//! Open only private, decrypted PostgreSQL custom-format database dumps.
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

const MAGIC: &[u8; 5] = b"PGDMP";

fn invalid() -> io::Error {
    io::Error::other("invalid recovered database dump")
}

fn valid_part(part: &str) -> bool {
    let Some(number) = part
        .strip_prefix("database-")
        .and_then(|part| part.strip_suffix(".dump.age"))
    else {
        return false;
    };
    number.len() == 3 && number.bytes().all(|byte| byte.is_ascii_digit())
}

pub(super) fn open(root: &Path, part: &str) -> io::Result<File> {
    if !valid_part(part) || !root.is_absolute() {
        return Err(invalid());
    }
    let decrypted = root.join(part.strip_suffix(".age").ok_or_else(invalid)?);
    let mut file = crate::private_file::open_private(&decrypted)?;
    let mut magic = [0; 5];
    file.read_exact(&mut magic).map_err(|_| invalid())?;
    if &magic != MAGIC {
        return Err(invalid());
    }
    file.seek(SeekFrom::Start(0)).map_err(|_| invalid())?;
    Ok(file)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, io::Read, os::unix::fs::PermissionsExt};

    fn write_private(path: &Path, bytes: &[u8]) {
        fs::write(path, bytes).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }

    #[test]
    fn opens_only_a_private_decrypted_database_dump_and_rewinds() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("database-001.dump");
        write_private(&path, b"PGDMPsynthetic custom archive bytes");
        let mut dump = open(root.path(), "database-001.dump.age").unwrap();
        assert_eq!(dump.stream_position().unwrap(), 0);
        let mut bytes = Vec::new();
        dump.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"PGDMPsynthetic custom archive bytes");
    }

    #[test]
    fn rejects_bad_part_names_and_non_custom_dump_magic() {
        let root = tempfile::tempdir().unwrap();
        write_private(&root.path().join("database-001.dump"), b"not a dump");
        for part in [
            "database-001.dump",
            "database-0001.dump.age",
            "database-abc.dump.age",
            "../database-001.dump.age",
            "database-001.dump.age/extra",
        ] {
            assert!(open(root.path(), part).is_err(), "part {part}");
        }
        assert!(open(root.path(), "database-001.dump.age").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_symlink_in_place_of_the_decrypted_dump() {
        let root = tempfile::tempdir().unwrap();
        let outside = root.path().join("outside");
        write_private(&outside, b"PGDMPsynthetic");
        std::os::unix::fs::symlink(&outside, root.path().join("database-002.dump")).unwrap();
        assert!(open(root.path(), "database-002.dump.age").is_err());
    }
}
