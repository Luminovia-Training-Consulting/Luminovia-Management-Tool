//! Private offline Storage drill. Only aggregate counts may leave this process.
use redb::{Database, Durability, TableDefinition, backends::FileBackend};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{DirBuilder, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Component, Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const EXPECTED: TableDefinition<&str, (u64, &[u8; 32])> = TableDefinition::new("objects");
const MAX_RECORD: u64 = 2 * 1024 * 1024;
const MAX_SAFE: u64 = (1 << 53) - 1;
const BATCH: usize = 2048;

#[derive(Deserialize)]
struct Object {
    path: String,
    bytes: u64,
    sha256: String,
}

fn input(path: &Path) -> Result<File> {
    use rustix::fs::{Mode, OFlags, open};
    let file = File::from(open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    if !file.metadata()?.is_file() {
        return Err("invalid file".into());
    }
    Ok(file)
}

fn relative(name: &str) -> Result<PathBuf> {
    if name.is_empty() || name.len() > 4096 || name.contains('\0') {
        return Err("invalid name".into());
    }
    let mut path = PathBuf::new();
    for piece in Path::new(name).components() {
        match piece {
            Component::Normal(part) => path.push(part),
            Component::CurDir => (),
            _ => return Err("invalid component".into()),
        }
    }
    Ok(path)
}

fn decode(hash: &str) -> Result<[u8; 32]> {
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err("bad digest".into());
    }
    let mut digest = [0; 32];
    for (i, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16)?;
    }
    Ok(digest)
}

// The index is an anonymous, disposable local file. Commit in bounded batches
// to release dirty pages without requiring crash recovery or a persistent log.
fn index(db: &Database, file: File) -> Result<(u64, u64)> {
    let mut source = BufReader::new(file);
    let mut line = Vec::new();
    let (mut count, mut bytes) = (0u64, 0u64);
    loop {
        let mut tx = db.begin_write()?;
        tx.set_durability(Durability::None)?;
        let mut table = tx.open_table(EXPECTED)?;
        for _ in 0..BATCH {
            line.clear();
            if source
                .by_ref()
                .take(MAX_RECORD + 1)
                .read_until(b'\n', &mut line)?
                == 0
            {
                drop(table);
                tx.commit()?;
                return Ok((count, bytes));
            }
            if line.len() as u64 > MAX_RECORD {
                return Err("record limit".into());
            }
            let row: Object = serde_json::from_slice(&line)?;
            let path = relative(&row.path)?;
            let name = path.to_str().ok_or("encoding")?;
            if name.is_empty()
                || table
                    .insert(name, (row.bytes, &decode(&row.sha256)?))?
                    .is_some()
            {
                return Err("invalid inventory".into());
            }
            bytes = bytes
                .checked_add(row.bytes)
                .filter(|n| *n <= MAX_SAFE)
                .ok_or("overflow")?;
            count += 1;
        }
        drop(table);
        tx.commit()?;
    }
}

fn directory(path: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).recursive(true).create(path)
}

fn extract(
    path: &Path,
    mut source: impl Read,
    size: u64,
    digest: &[u8; 32],
    buffer: &mut [u8],
) -> Result<()> {
    directory(path.parent().ok_or("missing parent")?)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    let mut hasher = Sha256::new();
    let mut written = 0;
    loop {
        let n = source.read(buffer)?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n])?;
        hasher.update(&buffer[..n]);
        written += n as u64;
    }
    if written != size || hasher.finalize()[..] != digest[..] {
        return Err("object mismatch".into());
    }
    Ok(())
}

fn check(archive: &Path, inventory: &Path, destination: Option<&Path>) -> Result<(u64, u64)> {
    let parent = archive.parent().ok_or("archive path")?;
    let db = Database::builder()
        .set_cache_size(16 << 20)
        .create_with_backend(FileBackend::new(tempfile::tempfile_in(parent)?))?;
    let (count, bytes) = index(&db, input(inventory)?)?;
    let stage = destination
        .map(|dest| {
            if dest.try_exists()? {
                return Err(io::Error::from(io::ErrorKind::AlreadyExists));
            }
            tempfile::Builder::new()
                .prefix(".objects-")
                .permissions(std::fs::Permissions::from_mode(0o700))
                .tempdir_in(dest.parent().ok_or(io::ErrorKind::InvalidInput)?)
        })
        .transpose()?;
    let file = input(archive)?;
    let length = file.metadata()?.len();
    if length < 512 || length % 512 != 0 {
        return Err("invalid archive length".into());
    }
    let mut tar = tar::Archive::new(BufReader::new(file));
    let mut members = tar.entries_with_seek()?.raw(true);
    let mut remaining = count;
    let mut buffer = vec![0; 256 * 1024];
    let mut pending = None;
    let mut extended = false;
    loop {
        let mut tx = db.begin_write()?;
        tx.set_durability(Durability::None)?;
        let mut table = tx.open_table(EXPECTED)?;
        let mut finished = false;
        for _ in 0..BATCH {
            let Some(entry) = members.next() else {
                finished = true;
                break;
            };
            let mut entry = entry?;
            let kind = entry.header().entry_type();
            let size = entry.size();
            if entry
                .raw_file_position()
                .checked_add(size)
                .is_none_or(|end| end > length)
            {
                return Err("short member".into());
            }
            // Raw iteration lets us cap metadata before the tar reader allocates it.
            if kind.is_gnu_longname() || kind.is_pax_local_extensions() {
                if extended || size > MAX_RECORD {
                    return Err("invalid extension".into());
                }
                extended = true;
                if kind.is_gnu_longname() {
                    let mut name = String::new();
                    entry.read_to_string(&mut name)?;
                    pending = Some(relative(name.strip_suffix('\0').unwrap_or(&name))?);
                } else {
                    for field in entry.pax_extensions()?.ok_or("invalid pax")? {
                        let field = field?;
                        match field.key()? {
                            "path" if pending.is_none() => {
                                pending = Some(relative(field.value()?)?)
                            }
                            "path" | "linkpath" | "size" => return Err("ambiguous metadata".into()),
                            k if k.starts_with("GNU.sparse") => return Err("sparse".into()),
                            _ => (),
                        }
                    }
                }
                continue;
            }
            extended = false;
            let name = match pending.take() {
                Some(name) => name,
                None => relative(std::str::from_utf8(&entry.path_bytes())?)?,
            };
            if kind.is_dir() && size == 0 {
                if let Some(root) = &stage {
                    directory(&root.path().join(name))?;
                }
                continue;
            }
            if !kind.is_file() {
                return Err("invalid entry type".into());
            }
            let expected = table
                .remove(name.to_str().ok_or("encoding")?)?
                .ok_or("unexpected entry")?;
            let (expected_size, digest) = expected.value();
            if size != expected_size {
                return Err("size mismatch".into());
            }
            if let Some(root) = &stage {
                extract(&root.path().join(name), entry, size, digest, &mut buffer)?;
            }
            remaining -= 1;
        }
        drop(table);
        tx.commit()?;
        if finished {
            break;
        }
    }
    // After the first end marker only zero padding can follow.
    let mut tail = tar.into_inner();
    loop {
        let n = tail.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        if buffer[..n].iter().any(|b| *b != 0) {
            return Err("unexpected trailer".into());
        }
    }
    if remaining != 0 || extended {
        return Err("incomplete archive".into());
    }
    if let (Some(root), Some(dest)) = (stage, destination) {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, root.path(), CWD, dest, RenameFlags::NOREPLACE)?;
        let _ = root.keep();
    }
    Ok((count, bytes))
}

pub fn run(archive: &Path, inventory: &Path, destination: Option<&Path>) -> io::Result<()> {
    let (files, bytes) = check(archive, inventory, destination)
        .map_err(|_| io::Error::other("Storage validation failed; private paths withheld."))?;
    println!("{}", serde_json::json!({"files":files,"bytes":bytes}));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom};

    fn totals(rows: &[(&str, u64)]) -> Result<(u64, u64)> {
        let mut file = tempfile::tempfile()?;
        for (path, bytes) in rows {
            writeln!(
                file,
                "{}",
                serde_json::json!({"path":path, "bytes":bytes, "sha256":"a".repeat(64)})
            )?;
        }
        file.seek(SeekFrom::Start(0))?;
        let db =
            Database::builder().create_with_backend(FileBackend::new(tempfile::tempfile()?))?;
        index(&db, file)
    }

    #[test]
    fn inventory_counts_only_safe_paths_and_exact_totals() {
        assert_eq!(
            totals(&[("bucket/a", 4), ("bucket/b", 8)]).unwrap(),
            (2, 12)
        );
        assert!(totals(&[("../outside", 4)]).is_err());
        assert!(totals(&[("a", MAX_SAFE), ("b", 1)]).is_err());
        assert!(totals(&[("a", 0), ("./a", 1)]).is_err());
    }
}
