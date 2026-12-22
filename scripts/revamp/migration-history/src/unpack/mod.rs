//! Authenticate an owned encrypted set in private scratch space. Only a
//! successful age exit and exact, complete byte inventory can publish a result.
mod age;
mod archive;
mod manifest;
#[cfg(target_os = "linux")]
pub(crate) mod reader;

use crate::private_file;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};
use zeroize::Zeroizing;

const CATALOG: &str = "catalog.json.age";
const ARCHIVE: &str = "files.tar.gz.age";
const MAX_CATALOG: u64 = 128 << 20;
const RESERVE: u64 = 1 << 30;

fn invalid() -> io::Error {
    io::Error::other("invalid private recovery input")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    backup: PathBuf,
    output: PathBuf,
    identity: PathBuf,
    age: PathBuf,
    manifest_sha256: Option<String>,
}

fn headroom(path: &Path, bytes: u64) -> io::Result<()> {
    let stat = rustix::fs::statvfs(path).map_err(|_| invalid())?;
    if bytes
        .checked_add(RESERVE)
        .is_none_or(|required| stat.f_bavail.saturating_mul(stat.f_frsize) < required)
    {
        return Err(io::Error::other("insufficient desktop recovery space"));
    }
    Ok(())
}

fn directory(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().mode(0o700).create(path)
}

fn create(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

// Keep the original directory open so a replacement at this pathname can
// never inherit its inode while the operation is still in progress.
struct Claim<'a> {
    path: &'a Path,
    handle: File,
    complete: bool,
}
impl<'a> Claim<'a> {
    fn acquire(path: &'a Path) -> io::Result<Self> {
        let parent = path.parent().ok_or_else(invalid)?;
        if path.file_name().is_none() || !parent.is_absolute() || parent.canonicalize()? != parent {
            return Err(invalid());
        }
        directory(path).map_err(|_| io::Error::other("recovery output must be new"))?;
        let handle = OpenOptions::new()
            .read(true)
            .custom_flags(
                (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::DIRECTORY).bits() as i32,
            )
            .open(path)?;
        Ok(Self {
            path,
            handle,
            complete: false,
        })
    }
    fn current(&self) -> bool {
        let (Ok(a), Ok(b)) = (self.handle.metadata(), self.path.symlink_metadata()) else {
            return false;
        };
        b.is_dir()
            && a.dev() == b.dev()
            && a.ino() == b.ino()
            && b.uid() == rustix::process::geteuid().as_raw()
            && b.mode() & 0o077 == 0
    }
}
impl Drop for Claim<'_> {
    fn drop(&mut self) {
        if !self.complete && self.current() {
            let _ = fs::remove_dir_all(self.path);
        }
    }
}

struct VerifiedReader<'a> {
    source: io::Take<&'a mut dyn Read>,
    digest: Sha256,
    count: u64,
}
impl Read for VerifiedReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.source.read(buf)?;
        self.digest.update(&buf[..n]);
        self.count += n as u64;
        Ok(n)
    }
}

fn verified<T>(
    source: &mut dyn Read,
    part: &Value,
    consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
) -> io::Result<T> {
    let length = part["plaintextBytes"].as_u64().ok_or_else(invalid)?;
    let mut reader = VerifiedReader {
        source: source.take(length.checked_add(1).ok_or_else(invalid)?),
        digest: Sha256::new(),
        count: 0,
    };
    let value = consume(&mut reader)?;
    let mut extra = [0; 1];
    if reader.read(&mut extra)? != 0
        || reader.count != length
        || part["plaintextSha256"] != migration_history::hex_lower(&reader.digest.finalize())
    {
        return Err(io::Error::other("decrypted recovery part mismatch"));
    }
    Ok(value)
}

fn unpack(req: &Request) -> io::Result<Value> {
    let identity = private_file::open_private(&req.identity)?;
    let pin = req.manifest_sha256.as_deref();
    let manifest = manifest::read(&req.backup, pin)?;
    let open = |name: &str| manifest::open(&req.backup, name, &manifest["parts"][name]);
    let mut claim = Claim::acquire(&req.output)?;
    headroom(&req.output, 0)?;
    let catalog: Value = age::decrypt(
        &req.age,
        &req.identity,
        open(CATALOG)?,
        Duration::from_secs(120),
        |source| {
            let mut bytes = Zeroizing::new(Vec::new());
            source.take(MAX_CATALOG + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_CATALOG {
                return Err(invalid());
            }
            serde_json::from_slice(&bytes).map_err(|_| invalid())
        },
    )?;
    let size = manifest::validate(&manifest, &catalog)?;
    headroom(&req.output, size)?;
    let mut catalog_file = io::BufWriter::new(create(&req.output.join("catalog.json"))?);
    serde_json::to_writer(&mut catalog_file, &catalog)?;
    catalog_file.flush()?;
    let parts = catalog["parts"].as_object().ok_or_else(invalid)?;
    let timeout = Duration::from_secs(1800);
    for (name, part) in parts {
        if name == ARCHIVE {
            continue;
        }
        let mut target = create(
            &req.output
                .join(name.strip_suffix(".age").ok_or_else(invalid)?),
        )?;
        age::decrypt(&req.age, &req.identity, open(name)?, timeout, |source| {
            verified(source, part, |reader| io::copy(reader, &mut target))
        })?;
    }
    let filesystem = req.output.join("filesystem");
    directory(&filesystem)?;
    let items = catalog["files"].as_array().ok_or_else(invalid)?;
    let report = age::decrypt(&req.age, &req.identity, open(ARCHIVE)?, timeout, |source| {
        verified(source, &parts[ARCHIVE], |reader| {
            archive::extract(reader, &filesystem, items)
        })
    })?;
    if manifest::read(&req.backup, pin)? != manifest
        || !claim.current()
        || !private_file::same_file(&identity.metadata()?, &req.identity.symlink_metadata()?)
    {
        return Err(io::Error::other("recovery inputs changed"));
    }
    serde_json::to_writer(
        create(&req.output.join("filesystem-verification.json"))?,
        &report,
    )?;
    let meta = claim.handle.metadata()?;
    claim.complete = true;
    Ok(
        json!({"status":"decrypted_and_files_verified","databases":manifest["databaseCount"],"regularFiles":report["regularFiles"],"restoredBytes":report["bytes"],"secretsPrinted":false,"device":meta.dev().to_string(),"inode":meta.ino().to_string()}),
    )
}

pub(crate) fn run() -> io::Result<()> {
    let mut request = Vec::new();
    io::stdin().lock().take(32769).read_to_end(&mut request)?;
    if request.len() > 32768 {
        return Err(invalid());
    }
    let req: Request = serde_json::from_slice(&request).map_err(|_| invalid())?;
    let result =
        unpack(&req).map_err(|_| io::Error::other("private recovery verification failed"))?;
    println!("{result}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_output_is_never_claimed_or_cleaned() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("restore");
        directory(&path).unwrap();
        let keep = path.join("another-run");
        fs::write(&keep, b"other").unwrap();
        assert!(Claim::acquire(&path).is_err());
        assert_eq!(fs::read(&keep).unwrap(), b"other");
    }
    #[test]
    fn failed_extraction_cleans_only_original_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("restore");
        let claim = Claim::acquire(&path).unwrap();
        fs::write(path.join("partial"), b"data").unwrap();
        drop(claim);
        assert!(!path.exists());
        let claim = Claim::acquire(&path).unwrap();
        fs::rename(&path, tmp.path().join("old")).unwrap();
        directory(&path).unwrap();
        fs::write(path.join("other"), b"keep").unwrap();
        drop(claim);
        assert!(path.join("other").exists());
    }
    #[test]
    fn checks_length_hash_and_full_consumption() {
        let part = json!({"plaintextBytes":4,"plaintextSha256":migration_history::sha256(b"test")});
        for (bytes, ok) in [
            (&b"test"[..], true),
            (&b"bad!"[..], false),
            (&b"tes"[..], false),
            (&b"tests"[..], false),
        ] {
            let result = verified(&mut io::Cursor::new(bytes), &part, |r| {
                io::copy(r, &mut io::sink())
            });
            assert_eq!(result.is_ok(), ok);
        }
        assert!(verified(&mut io::Cursor::new(b"test"), &part, |_| Ok(())).is_err());
    }
}
