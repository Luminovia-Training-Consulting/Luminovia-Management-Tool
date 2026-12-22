//! Linux-only, offline handover. Pin the source IDs and installation before
//! the first database read, then recheck them before publishing ciphertext.
mod encryption {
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
        if current.dev() != meta.dev() || current.ino() != meta.ino() || current.mode() & 0o077 != 0
        {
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
}
mod inventory;
mod process {
    //! Private host pipes. No shell, inherited stdin or Docker diagnostics in the
    //! export. Even a well-formed snapshot is unusable if any producer failed.
    use super::{STORAGE_BINARY, command, invalid};
    use luminovia_backend::identifiers::canonical_uuid;
    use std::{
        io::{self, BufRead, BufReader, Read},
        process::{Child, Command, Stdio},
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    const INVENTORY_LIMIT: u64 = 16 * 1024 * 1024;

    fn docker(args: &[&str]) -> Command {
        let mut cmd = command("docker");
        cmd.arg("--host=unix:///var/run/docker.sock").args(args);
        cmd
    }

    fn valid_container(id: &str) -> bool {
        id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }

    #[derive(Default)]
    struct Pipeline(Vec<Child>);

    impl Drop for Pipeline {
        fn drop(&mut self) {
            // This also runs after partial startup, timeout and consumer panic.
            for child in self.0.iter_mut().rev() {
                let _ = child.kill();
            }
            for child in &mut self.0 {
                let _ = child.wait();
            }
        }
    }

    impl Pipeline {
        fn finish(mut self) -> io::Result<()> {
            // EOF may precede exit. Check every stage, including the SQL producer.
            let deadline = Instant::now() + Duration::from_secs(30);
            while let Some(child) = self.0.last_mut() {
                match child.try_wait()? {
                    Some(status) if status.success() => {
                        self.0.pop();
                    }
                    None if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                    _ => return Err(invalid()),
                }
            }
            Ok(())
        }
    }

    fn stream<T>(
        commands: impl IntoIterator<Item = Command>,
        timeout: Duration,
        consume: impl FnOnce(&mut dyn BufRead) -> io::Result<T>,
    ) -> io::Result<T> {
        let mut children = Pipeline::default();
        let mut output = None;
        for mut cmd in commands {
            let stdin = output.take().map_or_else(Stdio::null, Stdio::from);
            let mut child = cmd
                .stdin(stdin)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            output = child.stdout.take();
            children.0.push(child);
        }
        let mut reader = BufReader::with_capacity(64 * 1024, output.ok_or_else(invalid)?);
        // A timeout applied only to wait() cannot interrupt a blocked pipe read.
        // The watchdog owns all writers and closes them on timeout or cancellation.
        let (done, signal) = mpsc::channel();
        let watchdog = thread::Builder::new().spawn(move || {
            signal.recv_timeout(timeout).map_err(|_| invalid())?;
            children.finish()
        })?;
        let result = consume(&mut reader).and_then(|value| {
            if reader.fill_buf()?.is_empty() {
                Ok(value)
            } else {
                Err(invalid())
            }
        });
        drop(reader);
        if result.is_ok() {
            let _ = done.send(());
        }
        drop(done);
        let status = watchdog.join().map_err(|_| invalid())?;
        let value = result?;
        status?;
        Ok(value)
    }

    pub(super) fn database<T>(
        db: &str,
        consume: impl FnOnce(&mut dyn BufRead) -> io::Result<T>,
    ) -> io::Result<T> {
        if !valid_container(db) {
            return Err(invalid());
        }
        // Re-exec the running inode so an atomic upgrade cannot mix two
        // releases between query generation, filtering and archive creation.
        let binary = "/proc/self/exe";
        let mut script = command(binary);
        script.arg("--offboard-read");
        let facts = docker(&[
            "exec", "-i", "--user", "postgres", db, "psql", "-wXqAt", "-U", "postgres", "-d",
            "postgres",
        ]);
        let mut filter = command(binary);
        filter.arg("--offboard-filter");
        stream([script, facts, filter], Duration::from_secs(600), consume)
    }

    pub(super) fn object<T>(
        storage: &str,
        path: &str,
        consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
    ) -> io::Result<T> {
        stream(
            [storage_command(storage, path)?],
            Duration::from_secs(300),
            |reader| consume(reader),
        )
    }

    fn storage_command(storage: &str, path: &str) -> io::Result<Command> {
        let mut parts = path.split('/');
        if !valid_container(storage)
            || !(0..3).all(|_| parts.next().is_some_and(canonical_uuid))
            || parts.next().is_some()
        {
            return Err(invalid());
        }
        Ok(docker(&["exec", storage, STORAGE_BINARY, path]))
    }

    pub(super) fn capture(args: &[&str]) -> io::Result<Vec<u8>> {
        if !matches!(args.first(), Some(&"ps" | &"inspect")) {
            return Err(invalid());
        }
        stream([docker(args)], Duration::from_secs(30), |reader| {
            let mut bytes = Vec::new();
            if reader.take(INVENTORY_LIMIT + 1).read_to_end(&mut bytes)? as u64 > INVENTORY_LIMIT {
                return Err(invalid());
            }
            Ok(bytes)
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_a_canonical_object_path_reaches_the_private_client() {
            let id = "b".repeat(64);
            let path = ["12345678-1234-4123-a123-123456789abc"; 3].join("/");
            let client = storage_command(&id, &path).unwrap();
            assert_eq!(client.get_program(), "docker");
            assert_eq!(
                client.get_args().collect::<Vec<_>>(),
                [
                    "--host=unix:///var/run/docker.sock",
                    "exec",
                    &id,
                    STORAGE_BINARY,
                    &path
                ]
            );
            assert!(storage_command(&id, "../foreign").is_err());
            assert!(storage_command("--help", &path).is_err());
        }

        fn collect(reader: &mut dyn BufRead) -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes)?;
            Ok(bytes)
        }

        #[test]
        fn checks_upstream_status_and_rejects_unconsumed_bytes() {
            let timeout = Duration::from_secs(5);
            let mut source = command("/usr/bin/printf");
            source.arg("example");
            assert_eq!(
                stream([source, command("/bin/cat")], timeout, collect).unwrap(),
                b"example"
            );
            assert!(
                stream(
                    [command("/bin/false"), command("/bin/cat")],
                    timeout,
                    collect
                )
                .is_err()
            );
            let mut source = command("/usr/bin/printf");
            source.arg("unconsumed");
            assert!(stream([source], timeout, |_| Ok(())).is_err());
        }

        #[test]
        fn watchdog_interrupts_a_stalled_pipe() {
            let mut source = command("/bin/sleep");
            source.arg("10");
            let start = Instant::now();
            assert!(stream([source], Duration::from_millis(50), collect).is_err());
            assert!(start.elapsed() < Duration::from_secs(5));
        }
    }
}
mod runtime {
    //! Runtime validation for the Linux offboarding operator. Pin each directory
    //! before descending, including the parents of the supplied installation root.
    use super::{invalid, uid};
    use luminovia_backend::identifiers::canonical_uuid;
    use serde::Deserialize;
    use std::{
        fs::{File, OpenOptions},
        io::{self, Read},
        os::{
            fd::AsRawFd,
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
        path::Path,
    };
    use zeroize::Zeroizing;

    fn child(dir: &File, name: &str) -> String {
        format!("/proc/self/fd/{}/{name}", dir.as_raw_fd())
    }

    fn directory(dir: &File, name: &str, private: bool) -> io::Result<File> {
        let fd = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_PATH)
            .open(child(dir, name))?;
        if private && fd.metadata()?.mode() & 0o077 != 0 {
            return Err(invalid());
        }
        Ok(fd)
    }

    fn root_directory(root: &Path) -> io::Result<File> {
        let path = root
            .to_str()
            .and_then(|v| v.strip_prefix('/'))
            .ok_or_else(invalid)?;
        let mut dir = File::open("/")?;
        let mut names = path.split('/').peekable();
        while let Some(name) = names.next() {
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            {
                return Err(invalid());
            }
            dir = directory(&dir, name, names.peek().is_none())?;
        }
        Ok(dir)
    }

    fn regular(dir: &File, name: &str, private: bool) -> io::Result<File> {
        // O_PATH avoids opening a FIFO or device before checking its type.
        let fd = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(child(dir, name))?;
        let info = fd.metadata()?;
        if !info.is_file() || info.nlink() != 1 || (private && info.mode() & 0o077 != 0) {
            return Err(invalid());
        }
        Ok(fd)
    }

    fn read(dir: &File, name: &str, private: bool) -> io::Result<Zeroizing<String>> {
        const LIMIT: u64 = 1024 * 1024;
        let fd = regular(dir, name, private)?;
        let mut value = Zeroizing::new(String::new());
        File::open(format!("/proc/self/fd/{}", fd.as_raw_fd()))?
            .take(LIMIT + 1)
            .read_to_string(&mut value)?;
        if value.len() as u64 > LIMIT {
            return Err(invalid());
        }
        Ok(value)
    }

    /// Release the lock at the end of the critical section, even when a
    /// concurrently spawned child still holds a duplicate until exec.
    pub(super) struct RuntimeLock(File);

    impl Drop for RuntimeLock {
        fn drop(&mut self) {
            let _ = self.0.unlock();
        }
    }

    pub(super) fn lock(root: &Path) -> io::Result<RuntimeLock> {
        let dir = root_directory(root)?;
        let fd = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .mode(0o600)
            .open(child(&dir, ".recovery.lock"))?;
        let info = fd.metadata()?;
        if !info.is_file() || info.nlink() != 1 || info.uid() != uid()? {
            return Err(invalid());
        }
        fd.try_lock().map_err(|_| invalid())?;
        Ok(RuntimeLock(fd))
    }

    #[derive(Deserialize)]
    struct Identity {
        version: u8,
        installation_id: String,
        edition: String,
        compose_project: String,
        backend_network: String,
        data_directory: String,
        backup_directory: String,
        browser_directory: String,
    }

    #[derive(Deserialize)]
    struct Receipt {
        version: u8,
        state: String,
        release: Release,
    }

    #[derive(Deserialize)]
    struct Release {
        installation_id: String,
        edition: String,
        source_revision: String,
    }

    fn environment(env: &str, identity: &Identity) -> io::Result<()> {
        let mut expected = std::collections::BTreeMap::from([
            ("COMPOSE_PROJECT_NAME", identity.compose_project.as_str()),
            ("ACADEMY_INSTALLATION_ID", identity.installation_id.as_str()),
            ("ACADEMY_EDITION", identity.edition.as_str()),
            ("PORTAL_DATA_DIR", identity.data_directory.as_str()),
            ("PORTAL_WWW_DIR", identity.browser_directory.as_str()),
            ("PORTAL_BACKEND_NETWORK", identity.backend_network.as_str()),
            ("POSTGRES_DB", "postgres"),
        ]);
        for line in env.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if let Some(target) = expected.get_mut(key) {
                let value = value
                    .strip_prefix('\'')
                    .and_then(|s| s.strip_suffix('\''))
                    .unwrap_or(value);
                if target.is_empty() || *target != value {
                    return Err(invalid());
                }
                *target = "";
            }
        }
        if expected.values().any(|v| !v.is_empty()) {
            return Err(invalid());
        }
        Ok(())
    }

    pub(super) fn check(root: &Path, id: &str, release: &str) -> io::Result<String> {
        if !canonical_uuid(id)
            || release.len() != 40
            || !release
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(invalid());
        }
        let dir = root_directory(root)?;
        directory(&dir, "backups", true)?;
        let browser = directory(&dir, "browser", true)?;
        let data = directory(&dir, "data", true)?;
        regular(&dir, "runtime.env.public.env", true)?;
        regular(&dir, "runtime.env.notification.env", true)?;
        let identity: Identity =
            serde_json::from_str(&read(&dir, "installation.json", true)?).map_err(|_| invalid())?;
        let receipt: Receipt =
            serde_json::from_str(&read(&browser, "release.json", true)?).map_err(|_| invalid())?;
        let project = format!("academy-{}", id.replace('-', ""));
        let base = root.to_str().ok_or_else(invalid)?;
        if identity.version != 1
            || identity.installation_id != id
            || !matches!(
                identity.edition.as_str(),
                "customer-managed" | "customer-self-hosted"
            )
            || identity.compose_project != project
            || identity.backend_network != format!("{project}-backend")
            || identity.data_directory != format!("{base}/data")
            || identity.browser_directory != format!("{base}/browser")
            || identity.backup_directory != format!("{base}/backups")
            || receipt.version != 1
            || receipt.state != "browser-staged"
            || receipt.release.installation_id != id
            || receipt.release.edition != identity.edition
            || receipt.release.source_revision != release
        {
            return Err(invalid());
        }
        environment(&read(&dir, "runtime.env", true)?, &identity)?;
        let postgres = directory(&data, "postgres", false)?;
        directory(&data, "storage", false)?;
        if read(&postgres, "PG_VERSION", false)?.trim_ascii() != "17" {
            return Err(invalid());
        }
        Ok(identity.edition)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;
        use std::{
            fs,
            os::unix::fs::{PermissionsExt, symlink},
        };

        const ID: &str = "12345678-1234-4123-a123-123456789abc";
        const REV: &str = "0123456789abcdef0123456789abcdef01234567";

        fn runtime() -> io::Result<tempfile::TempDir> {
            let temp = tempfile::Builder::new()
                .prefix("academy-")
                .tempdir_in("/tmp")?;
            let root = temp.path();
            for path in [
                "",
                "browser",
                "data",
                "data/postgres",
                "data/storage",
                "backups",
            ] {
                let path = root.join(path);
                fs::create_dir_all(&path)?;
                fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
            }
            let private = |name: &str, content: String| -> io::Result<()> {
                fs::write(root.join(name), content)?;
                fs::set_permissions(root.join(name), fs::Permissions::from_mode(0o600))
            };
            let project = format!("academy-{}", ID.replace('-', ""));
            let edition = "customer-managed";
            private(
            "installation.json",
            json!({
               "version":1,"installation_id":ID,"edition":edition,"compose_project":project,
               "backend_network":format!("{project}-backend"),"data_directory":root.join("data"),
               "browser_directory":root.join("browser"),"backup_directory":root.join("backups")
            })
            .to_string(),
        )?;
            private(
                "browser/release.json",
                json!({
                    "version":1,"state":"browser-staged","release":{
                        "installation_id":ID,"source_revision":REV,"edition":edition
                    }
                })
                .to_string(),
            )?;
            private("runtime.env.public.env", String::new())?;
            private("runtime.env.notification.env", String::new())?;
            let base = root.display();
            private(
                "runtime.env",
                format!(
                    "COMPOSE_PROJECT_NAME='{project}'\nACADEMY_INSTALLATION_ID={ID}\nACADEMY_EDITION={edition}\nPORTAL_DATA_DIR={base}/data\nPORTAL_WWW_DIR={base}/browser\nPORTAL_BACKEND_NETWORK={project}-backend\nPOSTGRES_DB=postgres\n"
                ),
            )?;
            fs::write(root.join("data/postgres/PG_VERSION"), "17\n")?;
            fs::write(root.join("data/postgres/postmaster.pid"), "123\n")?;
            Ok(temp)
        }

        #[test]
        fn online_export_requires_exact_receipt_and_unique_environment() -> io::Result<()> {
            let temp = runtime()?;
            let root = temp.path();
            assert_eq!(check(root, ID, REV)?, "customer-managed");
            assert!(check(root, ID, &"f".repeat(40)).is_err());
            assert!(check(root, &ID.to_uppercase(), REV).is_err());
            let path = root.join("runtime.env");
            let value = fs::read_to_string(&path)?;
            fs::write(path, format!("{value}POSTGRES_DB=postgres\n"))?;
            assert!(check(root, ID, REV).is_err());
            Ok(())
        }

        #[test]
        fn rejects_linked_or_exposed_inputs() -> io::Result<()> {
            let temp = runtime()?;
            let root = temp.path();
            let link = root.join("linked");
            symlink(root, &link)?;
            assert!(lock(&link).is_err());
            assert!(lock(&root.join("..")).is_err());
            fs::hard_link(root.join("installation.json"), root.join("alias"))?;
            assert!(check(root, ID, REV).is_err());
            fs::remove_file(root.join("alias"))?;
            fs::set_permissions(root.join("backups"), fs::Permissions::from_mode(0o755))?;
            assert!(check(root, ID, REV).is_err());
            Ok(())
        }

        #[test]
        fn lock_is_exclusive_until_drop() -> io::Result<()> {
            let temp = runtime()?;
            let dir = temp.path();
            let guard = lock(dir)?;
            assert!(lock(dir).is_err());
            let duplicate = guard.0.try_clone()?;
            drop(guard);
            let next = lock(dir)?;
            drop(duplicate);
            assert!(lock(dir).is_err());
            drop(next);
            fs::remove_file(dir.join(".recovery.lock"))?;
            symlink(dir.join("runtime.env"), dir.join(".recovery.lock"))?;
            assert!(lock(dir).is_err());
            Ok(())
        }
    }
}
#[cfg(test)]
mod tests;

use super::{archive, invalid};
use process::capture;
use serde_json::{Value, json};
use std::{
    cell::OnceCell,
    ffi::{OsStr, OsString},
    io::{self, BufRead, Read},
    path::Path,
    process::Command,
};

const STORAGE_BINARY: &str = "/usr/local/libexec/luminovia/luminovia-storage-export";

fn uid() -> io::Result<u32> {
    std::fs::read_to_string("/proc/self/status")?
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|values| values.split_ascii_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)
}

fn command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(not(test))]
    let path = OsString::from("/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin");
    #[cfg(test)]
    let path = std::env::var_os("PATH").unwrap_or_default();
    cmd.env_clear().env("PATH", path).env("LC_ALL", "C");
    cmd
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Containers {
    db: String,
    storage: String,
}

pub(super) trait Source {
    fn containers(&self, root: &Path, id: &str) -> io::Result<Containers>;
    fn database<T>(&self, consume: impl FnOnce(&mut dyn BufRead) -> io::Result<T>)
    -> io::Result<T>;
    fn object<T>(
        &self,
        path: &str,
        consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
    ) -> io::Result<T>;
}

struct Docker(OnceCell<Containers>);
impl Source for Docker {
    fn containers(&self, root: &Path, id: &str) -> io::Result<Containers> {
        let current = inventory::check(root, id)?;
        self.0.get_or_init(|| current.clone());
        Ok(current)
    }
    fn database<T>(
        &self,
        consume: impl FnOnce(&mut dyn BufRead) -> io::Result<T>,
    ) -> io::Result<T> {
        process::database(&self.0.get().ok_or_else(invalid)?.db, consume)
    }
    fn object<T>(
        &self,
        path: &str,
        consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
    ) -> io::Result<T> {
        process::object(&self.0.get().ok_or_else(invalid)?.storage, path, consume)
    }
}

fn export(
    root: &Path,
    id: &str,
    release: &str,
    recipient: &str,
    source: &impl Source,
) -> io::Result<Value> {
    let _lock = runtime::lock(root)?;
    let edition = runtime::check(root, id, release)?;
    let original = source.containers(root, id)?;
    let (path, sha256) = encryption::publish(
        root,
        recipient,
        |out| archive::pack(source, out, id, &edition, release),
        || {
            if runtime::check(root, id, release)? != edition
                || source.containers(root, id)? != original
            {
                return Err(invalid());
            }
            Ok(())
        },
    )?;
    Ok(
        json!({"installation_id":id,"release":release,"format":"luminovia-academy-export/1","export":path,"sha256":sha256}),
    )
}

pub(crate) fn run(args: &[OsString]) -> io::Result<Value> {
    let [root, id, release, flag, recipient] = args else {
        return Err(invalid());
    };
    if flag != "--recipient" || uid()? != 0 {
        return Err(invalid());
    }
    inventory::protected_binary(&std::env::current_exe()?)?;
    export(
        Path::new(root),
        id.to_str().ok_or_else(invalid)?,
        release.to_str().ok_or_else(invalid)?,
        recipient.to_str().ok_or_else(invalid)?,
        &Docker(OnceCell::new()),
    )
}
