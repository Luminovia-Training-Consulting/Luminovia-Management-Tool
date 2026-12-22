//! Keep plaintext on a pipe. Publish only verified ciphertext on the same
//! filesystem, without replacing an earlier customer's archive.
use super::{command, invalid};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Permissions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Stdio},
    time::{Duration, Instant},
};
use tempfile::{Builder, NamedTempFile};

struct Encryptor(Child);

impl Drop for Encryptor {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn recipient_allowed(recipient: &str) -> bool {
    // Restrict the command to a single native X25519 recipient. age itself
    // verifies the checksum and key before accepting the input.
    recipient.strip_prefix("age1").is_some_and(|key| {
        key.len() == 58 && key.bytes().all(|c| matches!(c, b'0' | b'2'..=b'9' | b'a' | b'c'..=b'h' | b'j'..=b'n' | b'p'..=b'z'))
    })
}

fn destination(directory: &Path) -> io::Result<PathBuf> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| invalid())?;
    Ok(directory.join(format!(
        "offboarding-{:032x}.zip.age",
        u128::from_be_bytes(random)
    )))
}

fn publish_ciphertext(staged: NamedTempFile, destination: &Path) -> io::Result<String> {
    const HEADER: &[u8] = b"age-encryption.org/v1\n";
    // Reopen verifies the same file and gives us an independent cursor after
    // the child's writes. Hash the bytes that will actually be published.
    staged.as_file().sync_all()?;
    let mut encrypted = staged.reopen()?;
    let meta = encrypted.metadata()?;
    let mut header = [0; HEADER.len()];
    encrypted.read_exact(&mut header)?;
    if header != HEADER || meta.nlink() != 1 || meta.mode() & 0o7777 != 0o600 {
        return Err(invalid());
    }
    let mut digest = Sha256::new();
    digest.update(header);
    struct HashWriter<'a>(&'a mut Sha256);
    impl io::Write for HashWriter<'_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let bytes = io::copy(&mut encrypted, &mut HashWriter(&mut digest))?;
    if bytes == 0 || bytes + HEADER.len() as u64 != meta.len() {
        return Err(invalid());
    }
    staged.persist_noclobber(destination).map_err(|e| e.error)?;
    Ok(luminovia_backend::hex::encode_lower(&digest.finalize()))
}

pub(super) fn publish(
    root: &Path,
    recipient: &str,
    pack: impl FnOnce(&mut ChildStdin) -> io::Result<()>,
    recheck: impl FnOnce() -> io::Result<()>,
) -> io::Result<(PathBuf, String)> {
    let backups = root.join("backups");
    if !recipient_allowed(recipient) || backups.canonicalize()? != backups {
        return Err(invalid());
    }
    let directory = File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(&backups)?;
    let meta = directory.metadata()?;
    if !meta.is_dir() || meta.mode() & 0o077 != 0 {
        return Err(invalid());
    }
    let staging = Builder::new()
        .prefix(".partial-export-")
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in(&backups)?;
    let output = NamedTempFile::new_in(staging.path())?;
    output
        .as_file()
        .set_permissions(Permissions::from_mode(0o600))?;
    let mut age = Encryptor(
        command("age")
            .args(["-r", recipient])
            .stdin(Stdio::piped())
            .stdout(Stdio::from(output.as_file().try_clone()?))
            .stderr(Stdio::null())
            .spawn()?,
    );
    let mut input = age.0.stdin.take().ok_or_else(invalid)?;
    pack(&mut input)?;
    drop(input);
    // Bound finalisation after EOF without imposing a size-dependent
    // deadline on the transfer itself.
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        match age.0.try_wait()? {
            Some(status) if status.success() => break,
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => return Err(invalid()),
        }
    }
    recheck()?;
    let current = fs::symlink_metadata(&backups)?;
    if current.dev() != meta.dev() || current.ino() != meta.ino() || current.mode() & 0o077 != 0 {
        return Err(invalid());
    }
    let path = destination(&backups)?;
    let digest = publish_ciphertext(output, &path)?;
    File::open(staging.path())?.sync_all()?;
    staging.close()?;
    directory.sync_all()?;
    Ok((path, digest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn only_native_age_addresses_are_accepted() {
        assert!(recipient_allowed(&format!("age1{}", "q".repeat(58))));
        for invalid in ["age1", "age-plugin-test", "-r", "ssh-rsa "] {
            assert!(!recipient_allowed(invalid));
        }
        assert!(!recipient_allowed(&format!("age1{}i", "q".repeat(57))));
    }

    #[test]
    fn publishes_the_ciphertext_digest_once_without_clobbering() {
        let root = tempfile::tempdir().unwrap();
        let target = destination(root.path()).unwrap();
        let body = b"age-encryption.org/v1\nfixture";
        let stage = |data: &[u8]| {
            let mut file = NamedTempFile::new_in(root.path()).unwrap();
            file.write_all(data).unwrap();
            file
        };
        assert!(publish_ciphertext(stage(b"plaintext"), &target).is_err());
        assert!(!target.exists());
        let hash = publish_ciphertext(stage(body), &target).unwrap();
        assert_eq!(
            hash,
            luminovia_backend::hex::encode_lower(&Sha256::digest(body))
        );
        let replacement = stage(b"age-encryption.org/v1\nreplacement");
        assert_eq!(
            publish_ciphertext(replacement, &target).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(target).unwrap(), body);
    }
}
