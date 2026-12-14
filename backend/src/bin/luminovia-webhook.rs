//! Bounded native dispatcher for tenant course webhooks.
#[cfg(all(target_os = "linux", feature = "finance-db"))]
#[path = "common/credential.rs"]
mod credential;
#[cfg(all(target_os = "linux", feature = "finance-db"))]
#[path = "webhook/network.rs"]
mod network;

#[cfg(all(target_os = "linux", feature = "finance-db"))]
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    match linux::run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(()) => {
            eprintln!("webhook worker unavailable");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(all(target_os = "linux", feature = "finance-db")))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}

#[cfg(all(target_os = "linux", feature = "finance-db"))]
mod linux {
    use crate::{credential, network};
    use luminovia_backend::{
        company_webhook_queue::CompanyWebhookQueue, company_webhook_round::dispatch_round,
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
    fn destinations() -> io::Result<BTreeMap<String, String>> {
        let raw = env::var("PORTAL_WEBHOOK_DESTINATIONS").map_err(|_| denied())?;
        if raw.len() > MAX_JSON {
            return Err(denied());
        }
        let values: BTreeMap<String, String> = serde_json::from_str(&raw).map_err(|_| denied())?;
        if values.is_empty()
            || values.len() > 100
            || !values
                .keys()
                .all(|k| luminovia_backend::company_webhook_queue::valid_alias(k))
        {
            return Err(denied());
        }
        Ok(values)
    }
    fn args() -> io::Result<bool> {
        match env::args().skip(1).collect::<Vec<_>>().as_slice() {
            [mode] if mode == "--run" => Ok(false),
            [mode] if mode == "--watch" => Ok(true),
            _ => Err(denied()),
        }
    }
    fn poll_seconds() -> io::Result<u64> {
        let raw = env::var("PORTAL_WEBHOOK_POLL_SECONDS").unwrap_or_else(|_| "60".into());
        let value = raw.parse::<u64>().map_err(|_| denied())?;
        if !(15..=3600).contains(&value) {
            return Err(denied());
        }
        Ok(value)
    }
    pub async fn run() -> Result<(), ()> {
        let watch = args().map_err(|_| ())?;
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
        let aliases: Vec<String> = targets.keys().cloned().collect();
        let mut resolver = network::Resolver::new(targets)?;
        let mut sender = network::Sender;
        let mut queue = CompanyWebhookQueue::new(&key, Path::new(SOCKET), uid).map_err(|_| ())?;
        let interval = if watch {
            poll_seconds().map_err(|_| ())?
        } else {
            60
        };
        let stop = Arc::new(AtomicBool::new(false));
        let signal_stop = stop.clone();
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .map_err(|_| ())?;
        let mut shutdown = tokio::spawn(async move {
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
            signal_stop.store(true, Ordering::Release);
        });
        let stopped = || stop.load(Ordering::Acquire);
        loop {
            for _ in 0..3 {
                match dispatch_round(&mut queue, &mut resolver, &mut sender, &aliases, &stopped)
                    .await
                {
                    Ok(counts) if counts.finished < 10 => break,
                    Ok(_) => (),
                    Err(_) if watch => {
                        eprintln!("webhook round unavailable");
                        break;
                    }
                    Err(_) => return Err(()),
                }
            }
            if !watch || stopped() {
                break;
            }
            tokio::select! {
                _ = sleep(Duration::from_secs(interval)) => {},
                _ = &mut shutdown => break,
            }
        }
        Ok(())
    }
}
