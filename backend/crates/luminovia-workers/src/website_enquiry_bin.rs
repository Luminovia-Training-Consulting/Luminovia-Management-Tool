#[cfg(target_os = "linux")]
mod linux {
    use luminovia_db::website_enquiry_http::Configuration;
    use luminovia_domain::hex::is_hex_key64;
    use std::{
        env, fs,
        io::{self, Read},
        os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        path::{Path, PathBuf},
    };
    use tokio::net::UnixListener;
    use zeroize::Zeroizing;

    const ENABLED: &str = "LUMINOVIA_WEBSITE_ENQUIRY_ENABLED";
    const DIRECTORY: &str = "/run/luminovia-website-enquiry";
    const INGRESS: &str = "/run/luminovia-website-enquiry/http.sock";
    const WORKER: &str = "/run/luminovia-edge/entry/entry.sock";
    const ERROR: &str = "website enquiry runtime configuration is invalid";

    type ProtectedCredential = (Zeroizing<Vec<u8>>, (u64, u64));

    fn denied() -> io::Error {
        io::Error::new(io::ErrorKind::PermissionDenied, ERROR)
    }

    fn current_uid() -> io::Result<u32> {
        Ok(tokio::net::UnixStream::pair()
            .map_err(|_| denied())?
            .0
            .peer_cred()
            .map_err(|_| denied())?
            .uid())
    }

    fn enabled(value: Result<String, env::VarError>) -> io::Result<bool> {
        match value {
            Ok(v) if v == "1" => Ok(true),
            Ok(v) if v == "0" => Ok(false),
            Err(env::VarError::NotPresent) => Ok(false),
            _ => Err(denied()),
        }
    }

    fn env_path(name: &str) -> io::Result<PathBuf> {
        let value = env::var_os(name).ok_or_else(denied)?;
        let path = PathBuf::from(value);
        if !path.is_absolute() {
            return Err(denied());
        }
        Ok(path)
    }

    fn read_secret(path: &Path, max: usize, owner: u32) -> io::Result<ProtectedCredential> {
        secure_file_parents(path, owner)?;
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .map_err(|_| denied())?;
        read_secret_file(file, max, owner)
    }

    fn read_secret_file(file: fs::File, max: usize, owner: u32) -> io::Result<ProtectedCredential> {
        let meta = file.metadata().map_err(|_| denied())?;
        if !meta.is_file()
            || meta.uid() != owner
            || meta.nlink() != 1
            || meta.mode() & 0o7777 != 0o600
            || meta.len() == 0
            || meta.len() > (max + 1) as u64
        {
            return Err(denied());
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(max + 1));
        file.take((max + 2) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| denied())?;
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
        }
        if bytes.is_empty() || bytes.len() > max {
            return Err(denied());
        }
        Ok((bytes, (meta.dev(), meta.ino())))
    }

    fn secure_file_parents(path: &Path, owner: u32) -> io::Result<()> {
        let parent = path.parent().ok_or_else(denied)?;
        let mut current = PathBuf::from("/");
        for component in parent.components().skip(1) {
            if !matches!(component, std::path::Component::Normal(_)) {
                return Err(denied());
            }
            current.push(component);
            let meta = fs::symlink_metadata(&current).map_err(|_| denied())?;
            if !meta.is_dir()
                || (meta.uid() != 0 && meta.uid() != owner)
                || meta.mode() & 0o022 != 0
                || meta.mode() & 0o7000 != 0
            {
                return Err(denied());
            }
        }
        Ok(())
    }

    fn uid(name: &str) -> io::Result<u32> {
        let raw = env::var(name).map_err(|_| denied())?;
        uid_value(&raw)
    }

    fn uid_value(raw: &str) -> io::Result<u32> {
        let value = raw.parse::<u32>().map_err(|_| denied())?;
        if value == 0 || value == u32::MAX || value.to_string() != raw {
            return Err(denied());
        }
        Ok(value)
    }

    fn secure_directory(owner: u32) -> io::Result<fs::File> {
        let run = fs::symlink_metadata("/run").map_err(|_| denied())?;
        if !run.is_dir() || run.uid() != 0 || run.mode() & 0o022 != 0 || run.mode() & 0o7000 != 0 {
            return Err(denied());
        }
        let meta = fs::symlink_metadata(DIRECTORY).map_err(|_| denied())?;
        if !meta.is_dir() || meta.uid() != owner || !matches!(meta.mode() & 0o7777, 0o710 | 0o750) {
            return Err(denied());
        }
        let dir = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(DIRECTORY)
            .map_err(|_| denied())?;
        let held = dir.metadata().map_err(|_| denied())?;
        if held.dev() != meta.dev() || held.ino() != meta.ino() {
            return Err(denied());
        }
        Ok(dir)
    }

    fn cleanup(dev: u64, ino: u64, directory: &fs::File) {
        let held = match directory.metadata() {
            Ok(m) => m,
            Err(_) => return,
        };
        let named = match fs::symlink_metadata(DIRECTORY) {
            Ok(m) => m,
            Err(_) => return,
        };
        if held.dev() != named.dev() || held.ino() != named.ino() {
            return;
        }
        if let Ok(meta) = fs::symlink_metadata(INGRESS)
            && meta.file_type().is_socket()
            && meta.dev() == dev
            && meta.ino() == ino
        {
            let _ = fs::remove_file(INGRESS);
        }
    }

    fn remove_stale_socket(path: &Path, owner: u32, directory: &fs::File) -> bool {
        if path.extension() != Some(std::ffi::OsStr::new("sock")) {
            return false;
        }
        let (Ok(held), Ok(named)) = (directory.metadata(), fs::symlink_metadata(DIRECTORY)) else {
            return false;
        };
        if held.dev() != named.dev() || held.ino() != named.ino() {
            return false;
        }
        let Ok(meta) = fs::symlink_metadata(path) else {
            return false;
        };
        if !meta.file_type().is_socket() || meta.uid() != owner || meta.nlink() != 1 {
            return false;
        }
        match std::os::unix::net::UnixStream::connect(path) {
            Err(err) if err.kind() == io::ErrorKind::ConnectionRefused => {}
            _ => return false,
        }
        let Ok(current) = fs::symlink_metadata(path) else {
            return false;
        };
        if !current.file_type().is_socket()
            || current.uid() != owner
            || current.nlink() != 1
            || current.dev() != meta.dev()
            || current.ino() != meta.ino()
        {
            return false;
        }
        fs::remove_file(path).is_ok()
    }

    fn bind_socket(
        path: &Path,
        owner: u32,
        directory: &fs::File,
    ) -> io::Result<std::os::unix::net::UnixListener> {
        match std::os::unix::net::UnixListener::bind(path) {
            Ok(listener) => Ok(listener),
            Err(err)
                if err.kind() == io::ErrorKind::AddrInUse
                    && remove_stale_socket(path, owner, directory) =>
            {
                std::os::unix::net::UnixListener::bind(path).map_err(|_| denied())
            }
            Err(_) => Err(denied()),
        }
    }

    pub async fn run() -> io::Result<()> {
        if !enabled(env::var(ENABLED))? {
            return Ok(());
        }
        let owner = current_uid()?;
        if owner == 0 {
            return Err(denied());
        }
        let directory = secure_directory(owner)?;
        let token_path = env_path("LUMINOVIA_WEBSITE_ENQUIRY_TOKEN_FILE")?;
        let key_path = env_path("LUMINOVIA_WEBSITE_ENQUIRY_IPC_KEY_FILE")?;
        let (token, token_identity) = read_secret(&token_path, 256, owner)?;
        let token = String::from_utf8(token.to_vec()).map_err(|_| denied())?;
        if !valid_token(&token) {
            return Err(denied());
        }
        let origin = env::var("LUMINOVIA_WEBSITE_ENQUIRY_ORIGIN").map_err(|_| denied())?;
        let privacy =
            env::var("LUMINOVIA_WEBSITE_ENQUIRY_PRIVACY_VERSION").map_err(|_| denied())?;
        let worker_uid = uid("LUMINOVIA_WEBSITE_ENQUIRY_WORKER_UID")?;
        let (key, key_identity) = read_secret(&key_path, 64, owner)?;
        if token_identity == key_identity {
            return Err(denied());
        }
        if !is_hex_key64(&key) {
            return Err(denied());
        }
        let configuration = Configuration {
            enabled: true,
            integration_token: token,
            website_origin: origin,
            privacy_notice_version: privacy,
        };
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .map_err(|_| denied())?;
        let mut interrupt =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
                .map_err(|_| denied())?;
        let standard = bind_socket(Path::new(INGRESS), owner, &directory)?;
        // A metadata failure leaves identity unknown; deliberately do not unlink blindly.
        let socket = match tokio::fs::symlink_metadata(INGRESS).await {
            Ok(m) => m,
            Err(_) => {
                drop(standard);
                return Err(denied());
            }
        };
        if !socket.file_type().is_socket() || socket.uid() != owner || socket.nlink() != 1 {
            drop(standard);
            return Err(denied());
        }
        let (dev, ino) = (socket.dev(), socket.ino());
        // Only the service UID can replace entries in the validated runtime
        // directory. The trusted root owner controls its parent.
        let configured =
            match tokio::fs::set_permissions(INGRESS, fs::Permissions::from_mode(0o660)).await {
                Ok(()) => tokio::fs::symlink_metadata(INGRESS).await,
                Err(err) => Err(err),
            };
        if !configured.is_ok_and(|meta| {
            meta.file_type().is_socket()
                && meta.dev() == dev
                && meta.ino() == ino
                && meta.mode() & 0o7777 == 0o660
        }) {
            cleanup(dev, ino, &directory);
            return Err(denied());
        }
        standard.set_nonblocking(true).map_err(|_| {
            cleanup(dev, ino, &directory);
            denied()
        })?;
        let listener = match UnixListener::from_std(standard) {
            Ok(l) => l,
            Err(_) => {
                cleanup(dev, ino, &directory);
                return Err(denied());
            }
        };
        let result = crate::website_enquiry_listener::serve(
            listener,
            configuration,
            Path::new(WORKER),
            worker_uid,
            key,
            async {
                tokio::select! { _ = interrupt.recv() => {}, _ = terminate.recv() => {} }
            },
        )
        .await;
        cleanup(dev, ino, &directory);
        drop(directory);
        result.map_err(|_| denied())
    }

    fn valid_token(token: &str) -> bool {
        token.is_ascii()
            && (32..=256).contains(&token.len())
            && !token.bytes().any(|b| b.is_ascii_control())
            && token.trim() == token
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{
            os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink},
            sync::atomic::{AtomicU64, Ordering},
        };
        static NEXT: AtomicU64 = AtomicU64::new(0);
        #[test]
        fn opt_in_parser_is_exact() {
            assert!(!enabled(Err(env::VarError::NotPresent)).unwrap());
            assert!(!enabled(Ok("0".into())).unwrap());
            assert!(enabled(Ok("1".into())).unwrap());
            assert!(
                enabled(Err(env::VarError::NotUnicode(std::ffi::OsString::from(
                    "x"
                ))))
                .is_err()
            );
            for value in ["", "true", " 1", "01"] {
                assert!(enabled(Ok(value.into())).is_err());
            }
        }
        #[test]
        fn uid_parser_rejects_root_and_noncanonical_values() {
            for value in ["0", "01", "+2", "4294967295", "x"] {
                assert!(parse_uid(value).is_err());
            }
            assert_eq!(parse_uid("10002").unwrap(), 10002);
        }
        fn parse_uid(raw: &str) -> io::Result<u32> {
            uid_value(raw)
        }
        #[test]
        fn token_and_key_constraints_are_exact() {
            assert!(valid_token(
                "fictional-integration-token-0123456789-abcdefgh"
            ));
            for bad in [
                "short",
                " fictional-integration-token-0123456789-abcdefgh",
                "fictional-integration-token-0123456789-abcdefgh\n",
                "fictional-integration-token-0123456789-abcdefgh\t",
            ] {
                assert!(!valid_token(bad));
            }
            assert!(is_hex_key64(&[b'a'; 64]));
            assert!(!is_hex_key64(&[b'g'; 64]));
        }
        #[test]
        fn secret_file_rejects_symlink_nonregular_and_unsafe_mode() {
            let dir = env::temp_dir().join(format!(
                "enquiry-secret-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            let regular = dir.join("secret");
            fs::write(&regular, b"fictional-secret-value-0123456789\n").unwrap();
            fs::set_permissions(&regular, fs::Permissions::from_mode(0o600)).unwrap();
            let owner = fs::metadata(&regular).unwrap().uid();
            let open = |p: &Path| {
                fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                    .open(p)
            };
            assert!(read_secret_file(open(&regular).unwrap(), 64, owner).is_ok());
            let link = dir.join("link");
            symlink(&regular, &link).unwrap();
            assert!(open(&link).is_err());
            let fifo = dir.join("fifo");
            let _ = std::process::Command::new("mkfifo").arg(&fifo).status();
            if fifo.exists() {
                assert!(read_secret_file(open(&fifo).unwrap(), 64, owner).is_err());
            }
            fs::set_permissions(&regular, fs::Permissions::from_mode(0o640)).unwrap();
            assert!(read_secret_file(open(&regular).unwrap(), 64, owner).is_err());
            fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[cfg(target_os = "linux")]
pub async fn run() -> std::process::ExitCode {
    match linux::run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => {
            eprintln!("website enquiry runtime unavailable");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub async fn run() -> std::process::ExitCode {
    eprintln!("website enquiry runtime unsupported");
    std::process::ExitCode::FAILURE
}
