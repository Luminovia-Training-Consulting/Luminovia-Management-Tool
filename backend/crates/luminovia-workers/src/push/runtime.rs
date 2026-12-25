//! One finite Web Push batch. Provider acceptance and queue completion are
//! distinct events. Never repeat a send after an ambiguous acknowledgement.
use super::{crypto, network, vapid};
use luminovia_auth::{credential, mail_delivery};
use luminovia_db::{invoice_repository::mail_worker::Lease, mail_notice_queue::MailNoticeQueue};
use network::Outcome;
use serde::Serialize;
use serde_json::{Value, json};
use std::{env, path::Path, time::Duration};
use tokio::time::{Instant, timeout_at};
use vapid::Vapid;

#[derive(Default, Serialize)]
pub(super) struct Counts {
    pub(super) accepted: u32,
    pub(super) retry: u32,
    pub(super) failed: u32,
    pub(super) uncertain: u32,
    pub(super) gone: u32,
    pub(super) suppressed: u32,
    pub(super) rpc_errors: u32,
}

pub(super) fn prepare(row: &Value, vapid: &Vapid) -> Result<(reqwest::Url, String, Vec<u8>), ()> {
    let token = row["device_token"].as_str().ok_or(())?;
    if token.len() != 36
        || !token.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
            }
        })
        || !matches!(row["locale"].as_str(), Some("de" | "en"))
    {
        return Err(());
    }
    let subscription = &row["subscription"];
    let url = network::endpoint(subscription["endpoint"].as_str().ok_or(())?)?;
    let authorization = vapid.authorization(&url.origin().ascii_serialization())?;
    let payload =
        serde_json::to_vec(&json!({"id":row["id"], "token":token, "locale":row["locale"]}))
            .map_err(|_| ())?;
    let keys = &subscription["keys"];
    let body = crypto::encrypt(
        keys["p256dh"].as_str().ok_or(())?,
        keys["auth"].as_str().ok_or(())?,
        &payload,
    )?;
    Ok((url, authorization, body))
}

pub(super) trait Queue {
    async fn prepare(&mut self, lease: &Lease) -> Result<Option<Value>, ()>;
    async fn finish(&mut self, lease: &Lease, result: Outcome) -> bool;
}
impl Queue for MailNoticeQueue<'_> {
    async fn prepare(&mut self, lease: &Lease) -> Result<Option<Value>, ()> {
        self.prepare_push(lease).await.map_err(|_| ())
    }
    async fn finish(&mut self, lease: &Lease, (outcome, code, retry): Outcome) -> bool {
        matches!(
            self.finish_push(lease, outcome, code, retry).await,
            Ok(true)
        )
    }
}

const PUSH_BATCH: usize = 20;
const MAX_DRAIN_ROUNDS: usize = 3;

impl Counts {
    fn processed(&self) -> usize {
        self.accepted
            .saturating_add(self.gone)
            .saturating_add(self.uncertain)
            .saturating_add(self.retry)
            .saturating_add(self.failed)
            .saturating_add(self.suppressed) as usize
    }
}

pub(super) async fn drain_rounds(
    mut stopped: impl FnMut() -> bool,
    mut round: impl AsyncFnMut() -> Result<Counts, ()>,
) -> Result<(), ()> {
    for _ in 0..MAX_DRAIN_ROUNDS {
        if stopped() {
            break;
        }
        let counts = round().await?;
        if counts.rpc_errors > 0 || counts.processed() < PUSH_BATCH {
            break;
        }
    }
    Ok(())
}

async fn batch(
    queue: &mut MailNoticeQueue<'_>,
    vapid: &Vapid,
    clients: &mut network::ClientPool,
    stopped: impl Fn() -> bool,
) -> Result<Counts, ()> {
    let deadline = Instant::now() + Duration::from_secs(240);
    queue.refresh_push().await.map_err(|_| ())?;
    let leases = queue.lease_push().await.map_err(|_| ())?;
    Ok(deliver_with_stop(
        queue,
        leases,
        deadline,
        stopped,
        async |row: &Value| match prepare(row, vapid) {
            Ok((url, auth, body)) => clients.transmit(url, auth, body).await,
            Err(()) => ("failed", Some("endpoint_or_keys_invalid"), None),
        },
    )
    .await)
}

pub(super) async fn deliver_with_stop(
    queue: &mut impl Queue,
    leases: Vec<Lease>,
    deadline: Instant,
    stopped: impl Fn() -> bool,
    mut send: impl AsyncFnMut(&Value) -> Outcome,
) -> Counts {
    let mut counts = Counts::default();
    for lease in leases {
        if stopped() {
            break;
        }
        if Instant::now() >= deadline {
            counts.rpc_errors += 1;
            break;
        }
        let row = match timeout_at(deadline, queue.prepare(&lease)).await {
            Ok(Ok(Some(row))) => row,
            Ok(Ok(None)) => {
                counts.suppressed += 1;
                continue;
            }
            _ => {
                counts.rpc_errors += 1;
                continue;
            }
        };
        let result = if row["id"].as_str() != Some(lease.id.as_str())
            || row["lease_token"].as_str() != Some(lease.lease_token.as_str())
        {
            ("failed", Some("lease_payload_invalid"), None)
        } else if Instant::now() >= deadline {
            // Preparation succeeded, but no provider request was started.
            ("retry", Some("provider_connection"), None)
        } else {
            timeout_at(deadline, send(&row)).await.unwrap_or((
                "uncertain",
                Some("provider_acceptance_unknown"),
                None,
            ))
        };
        match result.0 {
            "accepted" => counts.accepted += 1,
            "gone" => counts.gone += 1,
            "uncertain" => counts.uncertain += 1,
            "retry" => counts.retry += 1,
            _ => counts.failed += 1,
        }
        // Finalization retains its own 15s budget after the batch cutoff.
        if !queue.finish(&lease, result).await {
            counts.rpc_errors += 1;
        }
    }
    counts
}

fn sweep_seconds() -> Result<Duration, ()> {
    match env::var("PORTAL_WORKER_SWEEP_SECONDS") {
        Err(env::VarError::NotPresent) => Ok(Duration::from_secs(45)),
        Ok(v) => v
            .parse::<u64>()
            .ok()
            .filter(|v| (30..=60).contains(v))
            .map(Duration::from_secs)
            .ok_or(()),
        _ => Err(()),
    }
}

async fn execute(check: bool, watch: bool) -> Result<i32, ()> {
    let uid = tokio::net::UnixStream::pair()
        .map_err(|_| ())?
        .0
        .peer_cred()
        .map_err(|_| ())?
        .uid();
    if uid == 0
        || ["PORTAL_PUSH_SERVICE_KEY", "PORTAL_PUSH_VAPID_PRIVATE_KEY"]
            .iter()
            .any(|key| env::var_os(key).is_some())
    {
        return Err(());
    }
    let worker_uid = mail_delivery::worker_uid().map_err(|_| ())?;
    let key = credential::secret("LUMINOVIA_MAIL_WORKER_KEY_FILE", 64, uid).map_err(|_| ())?;
    let private =
        credential::secret("LUMINOVIA_PUSH_VAPID_PRIVATE_KEY_FILE", 43, uid).map_err(|_| ())?;
    let public = env::var("PORTAL_PUSH_VAPID_PUBLIC_KEY").map_err(|_| ())?;
    let subject = env::var("PORTAL_PUSH_VAPID_SUBJECT")
        .unwrap_or_else(|_| "mailto:info@luminovia.org".into());
    let vapid = Vapid::new(&public, &private, &subject)?;
    drop(private);
    let sweep = sweep_seconds()?;
    let mut queue =
        MailNoticeQueue::new(&key, Path::new("/run/luminovia-mail/mail.sock"), worker_uid)
            .map_err(|_| ())?;
    if check {
        println!(
            "{}",
            json!({"status":"configuration_valid","network_calls":0})
        );
        return Ok(0);
    }
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate()).map_err(|_| ())?;
    let mut interrupt = signal(SignalKind::interrupt()).map_err(|_| ())?;
    let stop = Arc::new(AtomicBool::new(false));
    let notify = Arc::new(tokio::sync::Notify::new());
    let signal_stop = stop.clone();
    let signal_notify = notify.clone();
    let signal_task = tokio::spawn(async move {
        tokio::select! {
            _ = terminate.recv() => {},
            _ = interrupt.recv() => {},
        }
        signal_stop.store(true, Ordering::Release);
        signal_notify.notify_waiters();
    });
    let mut clients = network::ClientPool::default();
    if !watch {
        // Finite oneshot: stop between leased rows on SIGTERM after finishing in-flight send.
        let stopped = || stop.load(Ordering::Acquire);
        let result = batch(&mut queue, &vapid, &mut clients, stopped).await;
        signal_task.abort();
        let counts = result?;
        let mut summary = serde_json::to_value(&counts).map_err(|_| ())?;
        summary["status"] = json!("batch_complete");
        println!("{summary}");
        return Ok(i32::from(
            counts.failed + counts.uncertain + counts.retry + counts.rpc_errors > 0,
        ));
    }
    let mut push_seq = 0u64;
    loop {
        if stop.load(Ordering::Acquire) {
            signal_task.abort();
            println!("{}", json!({"status":"shutdown"}));
            return Ok(0);
        }
        let stopped = || stop.load(Ordering::Acquire);
        if drain_rounds(stopped, async || {
            let result = batch(&mut queue, &vapid, &mut clients, stopped).await;
            if let Ok(counts) = &result {
                let mut summary = serde_json::to_value(counts).map_err(|_| ())?;
                summary["status"] = json!("batch_complete");
                println!("{summary}");
            }
            result
        })
        .await
        .is_err()
        {
            eprintln!("{}", json!({"status":"rpc_unavailable"}));
        }
        if stop.load(Ordering::Acquire) {
            signal_task.abort();
            println!("{}", json!({"status":"shutdown"}));
            return Ok(0);
        }
        let wait_stop = notify.notified();
        tokio::pin!(wait_stop);
        if stop.load(Ordering::Acquire) {
            signal_task.abort();
            println!("{}", json!({"status":"shutdown"}));
            return Ok(0);
        }
        tokio::select! {
            _ = &mut wait_stop => {
                signal_task.abort();
                println!("{}", json!({"status":"shutdown"}));
                return Ok(0);
            }
            result = queue.wait_push_wakeup(push_seq, sweep) => {
                match result {
                    Ok((new_seq, _)) => push_seq = new_seq,
                    Err(_) => {
                        tokio::select! {
                            _ = &mut wait_stop => {
                                signal_task.abort();
                                println!("{}", json!({"status":"shutdown"}));
                                return Ok(0);
                            }
                            _ = tokio::time::sleep(sweep) => {}
                        }
                    }
                }
            }
        }
    }
}

pub async fn main() -> i32 {
    let args: Vec<_> = env::args_os().skip(1).collect();
    main_with_args(&args).await
}

pub async fn main_with_args(args: &[std::ffi::OsString]) -> i32 {
    let (check, watch) = match args {
        [arg] if arg == "--check" => (true, false),
        [arg] if arg == "--run" => (false, false),
        [arg] if arg == "--watch" => (false, true),
        [a, b] if (a == "--run" && b == "--watch") || (a == "--watch" && b == "--run") => {
            (false, true)
        }
        [] => (false, false),
        _ => return 2,
    };
    if !check && (args.is_empty() || env::var("PORTAL_PUSH_ENABLED").as_deref() != Ok("true")) {
        println!(
            "{}",
            json!({"status":"disabled_or_dry_run","network_calls":0})
        );
        return 0;
    }
    execute(check, watch).await.unwrap_or_else(|_| {
        eprintln!("push_worker_failed");
        1
    })
}
