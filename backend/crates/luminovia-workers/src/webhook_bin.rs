//! Bounded native dispatcher for tenant course webhooks.
#[cfg(target_os = "linux")]
mod ownership {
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
}
#[cfg(target_os = "linux")]
pub async fn run() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    run_with_args(&args).await
}

#[cfg(target_os = "linux")]
pub async fn run_with_args(args: &[std::ffi::OsString]) -> std::process::ExitCode {
    if let [mode, alias] = args
        && mode == "--check-destination"
    {
        let status = linux::probe(alias.to_str().unwrap_or_default()).await;
        println!("{}", serde_json::json!({"status":status}));
        return if status == "tls_verified" {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        };
    }
    match linux::run(args).await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(()) => {
            eprintln!("webhook worker unavailable");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub async fn run() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}

#[cfg(not(target_os = "linux"))]
pub async fn run_with_args(_args: &[std::ffi::OsString]) -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}

#[cfg(target_os = "linux")]
mod linux {
    use crate::webhook::network;
    use luminovia_auth::credential;
    use luminovia_db::{
        company_webhook_queue::CompanyWebhookQueue,
        company_webhook_round::{RoundCounts, dispatch_round},
    };
    use std::{
        collections::BTreeMap,
        env, io,
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };
    use tokio::time::sleep;

    const SOCKET: &str = "/run/luminovia-webhook/webhook.sock";
    const MAX_JSON: usize = 65_536;

    fn denied() -> io::Error {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "invalid webhook configuration",
        )
    }
    fn current_uid() -> io::Result<u32> {
        Ok(tokio::net::UnixStream::pair()
            .map_err(|_| denied())?
            .0
            .peer_cred()
            .map_err(|_| denied())?
            .uid())
    }
    fn worker_uid() -> io::Result<u32> {
        let raw = env::var("LUMINOVIA_WEBHOOK_WORKER_UID").map_err(|_| denied())?;
        let value = raw.parse::<u32>().map_err(|_| denied())?;
        if value == 0 || value == u32::MAX || value.to_string() != raw {
            return Err(denied());
        }
        Ok(value)
    }
    // Never let a repeated tenant alias silently replace the reviewed URL.
    fn destinations() -> io::Result<BTreeMap<String, String>> {
        let raw = env::var("PORTAL_WEBHOOK_DESTINATIONS").map_err(|_| denied())?;
        parse_destinations(&raw)
    }
    fn parse_destinations(raw: &str) -> io::Result<BTreeMap<String, String>> {
        use serde::de::{Deserializer, Error, MapAccess, Visitor};
        struct Targets;
        impl<'de> Visitor<'de> for Targets {
            type Value = BTreeMap<String, String>;
            fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                out.write_str("a map of unique webhook destinations")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut values = BTreeMap::new();
                while let Some((alias, url)) = map.next_entry::<String, String>()? {
                    if values.len() == 100 || values.insert(alias, url).is_some() {
                        return Err(A::Error::custom("invalid destination map"));
                    }
                }
                Ok(values)
            }
        }
        if raw.len() > MAX_JSON {
            return Err(denied());
        }
        let mut decoder = serde_json::Deserializer::from_str(raw);
        let values = (&mut decoder)
            .deserialize_map(Targets)
            .map_err(|_| denied())?;
        decoder.end().map_err(|_| denied())?;
        Ok(values)
    }
    pub async fn probe(alias: &str) -> &'static str {
        if env::var_os("PORTAL_WEBHOOK_DESTINATIONS").is_none() {
            return "unknown_destination";
        }
        let Some(mut resolver) = destinations()
            .ok()
            .and_then(|values| network::Resolver::new(values).ok())
        else {
            return "invalid_configuration";
        };
        resolver.check(alias).await
    }
    fn poll_seconds() -> io::Result<u64> {
        let raw = match env::var("PORTAL_WEBHOOK_POLL_SECONDS") {
            Ok(value) => value,
            Err(env::VarError::NotPresent) => return Ok(60),
            Err(_) => return Err(denied()),
        };
        let value = raw.parse::<u64>().map_err(|_| denied())?;
        if !(15..=3600).contains(&value) {
            return Err(denied());
        }
        Ok(value)
    }
    fn sweep_seconds() -> io::Result<Duration> {
        let raw = match env::var("PORTAL_WORKER_SWEEP_SECONDS") {
            Ok(value) => value,
            Err(env::VarError::NotPresent) => return Ok(Duration::from_secs(45)),
            Err(_) => return Err(denied()),
        };
        let value = raw.parse::<u64>().map_err(|_| denied())?;
        if !(30..=60).contains(&value) {
            return Err(denied());
        }
        Ok(Duration::from_secs(value))
    }
    // Drain ready backlog sequentially, then give other workers a turn.
    // The current lease always finishes before observing a stop request.
    async fn drain(
        stopped: impl Fn() -> bool,
        mut dispatch: impl AsyncFnMut() -> Result<RoundCounts, ()>,
    ) -> Result<(), ()> {
        for _ in 0..3 {
            if stopped() || !dispatch().await?.is_full() {
                break;
            }
        }
        Ok(())
    }

    pub(super) async fn run(args: &[std::ffi::OsString]) -> Result<(), ()> {
        let [mode] = args else {
            return Err(());
        };
        let watch = mode == "--watch";
        let check = mode == "--check";
        if !(watch || check || mode == "--run") {
            return Err(());
        }
        if env::var("PORTAL_RUST_WEBHOOK_WORKER").as_deref() != Ok("1") {
            return Err(());
        }
        if !matches!(
            env::var("PORTAL_RUST_STORAGE_ONLY").as_deref(),
            Ok("0" | "1") | Err(env::VarError::NotPresent)
        ) || env::var_os("PORTAL_WEBHOOK_SERVICE_KEY").is_some()
        {
            return Err(());
        }
        let owner = current_uid().map_err(|_| ())?;
        if owner == 0 {
            return Err(());
        }
        let uid = worker_uid().map_err(|_| ())?;
        let key =
            credential::secret("LUMINOVIA_WEBHOOK_WORKER_KEY_FILE", 64, owner).map_err(|_| ())?;
        let targets = destinations().map_err(|_| ())?;
        if targets.is_empty() {
            return Err(());
        }
        let aliases: Vec<String> = targets.keys().cloned().collect();
        let mut resolver = network::Resolver::new(targets)?;
        let mut sender = network::Sender;
        let mut queue = CompanyWebhookQueue::new(&key, Path::new(SOCKET), uid).map_err(|_| ())?;
        if watch || check {
            let _ = poll_seconds().map_err(|_| ())?;
        }
        let sweep = sweep_seconds().map_err(|_| ())?;
        if check {
            println!(
                "{}",
                serde_json::json!({"status":"configuration_valid","network_calls":0,"destinations":aliases.len()})
            );
            return Ok(());
        }
        // The check-only paths never contend with a running dispatcher.
        let owner =
            super::ownership::DispatchOwner::acquire(Path::new(SOCKET), uid).map_err(|_| ())?;
        let stop = Arc::new(AtomicBool::new(false));
        let signal_stop = stop.clone();
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .map_err(|_| ())?;
        let mut shutdown = tokio::spawn(async move {
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
            signal_stop.store(true, Ordering::Release);
        });
        let stopped = || stop.load(Ordering::Acquire) || !owner.current();
        let mut webhook_seq = 0u64;
        loop {
            if drain(&stopped, async || {
                dispatch_round(&mut queue, &mut resolver, &mut sender, &aliases, &stopped)
                    .await
                    .map_err(|_| ())
            })
            .await
            .is_err()
            {
                if !watch {
                    return Err(());
                }
                eprintln!("webhook round unavailable");
            }
            if !owner.current() {
                return Err(());
            }
            if !watch || stop.load(Ordering::Acquire) {
                break;
            }
            tokio::select! {
                result = queue.wait_webhook_wakeup(webhook_seq, sweep) => {
                    match result {
                        Ok((new_seq, _)) => webhook_seq = new_seq,
                        Err(_) => {
                            tokio::select! {
                                _ = sleep(sweep) => {},
                                _ = &mut shutdown => break,
                            }
                        }
                    }
                }
                _ = &mut shutdown => break,
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn reject_duplicate_escaped_aliases_and_trailing_or_excessive_configuration() {
            for bad in [
                r#"{"a":"one","\u0061":"two"}"#,
                r#"{"a":"one"} {}"#,
                r#"{"a":42}"#,
                "[]",
            ] {
                assert!(parse_destinations(bad).is_err());
            }
            assert!(parse_destinations(&" ".repeat(MAX_JSON + 1)).is_err());
            let mut entries: BTreeMap<_, _> = (0..100).map(|i| (i.to_string(), "target")).collect();
            assert_eq!(
                parse_destinations(&serde_json::to_string(&entries).unwrap())
                    .unwrap()
                    .len(),
                100
            );
            entries.insert("extra".into(), "target");
            assert!(parse_destinations(&serde_json::to_string(&entries).unwrap()).is_err());
        }
        #[tokio::test]
        async fn backlog_yields_after_three_full_rounds_or_first_partial_round() {
            for (ready, expected) in [(0, 1), (10, 2), (19, 2), (30, 3), (90, 3)] {
                let mut rounds = 0;
                let mut remaining = ready;
                drain(
                    || false,
                    async || {
                        rounds += 1;
                        let finished = remaining.min(10);
                        remaining -= finished;
                        Ok(RoundCounts { finished })
                    },
                )
                .await
                .unwrap();
                assert_eq!(rounds, expected);
            }
        }
        #[tokio::test]
        async fn stop_or_failure_prevents_another_lease_in_the_same_poll() {
            let stop = std::cell::Cell::new(false);
            let mut rounds = 0;
            drain(
                || stop.get(),
                async || {
                    stop.set(true);
                    rounds += 1;
                    Ok(RoundCounts { finished: 10 })
                },
            )
            .await
            .unwrap();
            assert_eq!(rounds, 1);
            assert!(
                drain(
                    || false,
                    async || {
                        rounds += 1;
                        Err(())
                    }
                )
                .await
                .is_err()
            );
            assert_eq!(rounds, 2);
        }
    }
}
