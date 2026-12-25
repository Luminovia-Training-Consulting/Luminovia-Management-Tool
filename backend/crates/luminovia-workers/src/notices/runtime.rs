use jiff::{Timestamp, tz::TimeZone};
use luminovia_auth::{credential, mail_delivery};
use luminovia_db::{
    mail_notice_assembly::{Edition, PortalOrigin},
    mail_notice_delivery::{MailDeliveryConfig, MailNoticeDelivery},
    mail_notice_queue::MailNoticeQueue,
    mail_notice_relay::ProtectedMailRelay,
    mail_notice_round::{TokioClock, run_round},
};
use std::{env, io, path::Path, time::Duration};

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "invalid notification worker configuration",
    )
}
fn number(name: &str, default: usize, max: usize) -> io::Result<usize> {
    match env::var(name) {
        Err(env::VarError::NotPresent) => Ok(default),
        Ok(v) => v
            .parse::<usize>()
            .ok()
            .filter(|v| *v > 0 && *v <= max)
            .ok_or_else(invalid),
        _ => Err(invalid()),
    }
}
fn sweep_seconds() -> io::Result<Duration> {
    match env::var("PORTAL_WORKER_SWEEP_SECONDS") {
        Err(env::VarError::NotPresent) => Ok(Duration::from_secs(45)),
        Ok(v) => v
            .parse::<u64>()
            .ok()
            .filter(|v| (30..=60).contains(v))
            .map(Duration::from_secs)
            .ok_or_else(invalid),
        _ => Err(invalid()),
    }
}
fn date() -> String {
    Timestamp::now()
        .to_zoned_datetime(TimeZone::UTC)
        .strftime("%a, %d %b %Y %H:%M:%S +0000")
        .to_string()
}
pub async fn main() -> i32 {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    main_with_args(&args).await
}
pub async fn main_with_args(args: &[std::ffi::OsString]) -> i32 {
    let mut run = false;
    let mut check = false;
    let mut watch = false;
    let mut watch_academy = false;
    for arg in args {
        match arg.to_str() {
            Some("--run") if !run => run = true,
            Some("--check") if !check => check = true,
            Some("--watch") if !watch && !watch_academy => watch = true,
            Some("--watch-academy") if !watch && !watch_academy => watch_academy = true,
            _ => {
                eprintln!("invalid arguments");
                return 2;
            }
        }
    }
    if run && check || (watch || watch_academy) && !run {
        eprintln!("invalid arguments");
        return 2;
    }
    if !run && !check {
        println!("{{\"status\":\"dry_run\",\"network_calls\":0}}");
        return 0;
    }
    if env::var("PORTAL_NOTIFICATION_MAIL_ENABLED").as_deref() != Ok("true") {
        println!("{{\"status\":\"disabled\",\"network_calls\":0}}");
        return 0;
    }
    match execute(run, check, watch, watch_academy).await {
        Ok(code) => code,
        Err(_) => {
            eprintln!("{{\"status\":\"configuration_invalid\"}}");
            2
        }
    }
}
const MAX_DRAIN_ROUNDS: usize = 3;

async fn drain_rounds<E>(
    batch: usize,
    mut stopped: impl FnMut() -> bool,
    mut round: impl AsyncFnMut() -> Result<luminovia_db::mail_notice_round::RoundCounts, E>,
) -> Result<(), E> {
    for _ in 0..MAX_DRAIN_ROUNDS {
        if stopped() {
            break;
        }
        let counts = round().await?;
        let processed = counts
            .accepted
            .saturating_add(counts.retry)
            .saturating_add(counts.failed)
            .saturating_add(counts.uncertain)
            .saturating_add(counts.suppressed);
        if counts.rpc_errors > 0 || (processed as usize) < batch {
            break;
        }
    }
    Ok(())
}

async fn execute(run: bool, check: bool, watch: bool, watch_academy: bool) -> io::Result<i32> {
    let uid = tokio::net::UnixStream::pair()
        .map_err(|_| invalid())?
        .0
        .peer_cred()
        .map_err(|_| invalid())?
        .uid();
    if uid == 0 {
        return Err(invalid());
    }
    let edition = match env::var("PORTAL_NOTIFICATION_EDITION").as_deref() {
        Ok("academy") => Edition::Academy,
        Ok("internal") | Err(env::VarError::NotPresent) => Edition::Standard,
        _ => return Err(invalid()),
    };
    if watch_academy && (!run || edition != Edition::Academy) {
        return Err(invalid());
    }
    if env::var_os("PORTAL_NOTIFICATION_SERVICE_KEY").is_some()
        || env::var_os("PORTAL_NOTIFICATION_SMTP_PASSWORD").is_some()
    {
        return Err(invalid());
    }
    let expected_uid = mail_delivery::worker_uid()?;
    let key = credential::secret("LUMINOVIA_MAIL_WORKER_KEY_FILE", 64, uid)?;
    let password = credential::secret("LUMINOVIA_NOTIFICATION_SMTP_PASSWORD_FILE", 1024, uid)?;
    let mut queue = MailNoticeQueue::new(
        &key,
        Path::new("/run/luminovia-mail/mail.sock"),
        expected_uid,
    )
    .map_err(|_| invalid())?;
    let timeout =
        Duration::from_secs(number("PORTAL_NOTIFICATION_TIMEOUT_SECONDS", 15, 20)? as u64);
    let batch = number("PORTAL_NOTIFICATION_BATCH", 10, 20)?;
    let sweep = sweep_seconds()?;
    let portal =
        PortalOrigin::parse(&env::var("PORTAL_NOTIFICATION_APP_ORIGIN").map_err(|_| invalid())?)
            .map_err(|_| invalid())?;
    let username = env::var("PORTAL_NOTIFICATION_SMTP_USERNAME").map_err(|_| invalid())?;
    let mut delivery = MailNoticeDelivery::new(
        ProtectedMailRelay::new(edition),
        date,
        MailDeliveryConfig {
            edition,
            portal,
            smtp_username: username,
            smtp_password: password,
            ehlo: "localhost".to_owned(),
            per_io_timeout: timeout,
        },
    )
    .map_err(|_| invalid())?;
    if check {
        println!("{{\"status\":\"configuration_valid\",\"network_calls\":0}}");
        return Ok(0);
    }
    let looping = watch || watch_academy;
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let signal_stop = stop.clone();
    let shutdown = async {
        tokio::select! {
            _ = terminate.recv() => {},
            _ = interrupt.recv() => {},
        }
        signal_stop.store(true, std::sync::atomic::Ordering::Release);
    };
    tokio::pin!(shutdown);
    let mut mail_seq = 0u64;
    loop {
        // A signal received during the previous idle wait prevents another
        // lease round from starting. Once a round starts, let it settle every
        // lease it acquired before honoring shutdown.
        if stop.load(std::sync::atomic::Ordering::Acquire)
            || tokio::select! {
                biased;
                _ = &mut shutdown => true,
                _ = std::future::ready(()) => false,
            }
        {
            println!("{{\"status\":\"shutdown\"}}");
            return Ok(0);
        }
        if !looping {
            match run_round(
                &mut queue,
                &mut delivery,
                &TokioClock,
                edition == Edition::Academy,
                batch,
                Duration::from_secs(240),
                timeout,
            )
            .await
            {
                Ok(c) => {
                    println!(
                        "{{\"status\":\"batch_complete\",\"accepted\":{},\"retry\":{},\"failed\":{},\"uncertain\":{},\"suppressed\":{},\"rpc_errors\":{}}}",
                        c.accepted, c.retry, c.failed, c.uncertain, c.suppressed, c.rpc_errors
                    );
                    return Ok(i32::from(
                        c.retry + c.failed + c.uncertain + c.rpc_errors > 0,
                    ));
                }
                Err(_) => {
                    eprintln!("{{\"status\":\"rpc_unavailable\"}}");
                    return Ok(1);
                }
            }
        }
        let stopped = || stop.load(std::sync::atomic::Ordering::Acquire);
        if drain_rounds(batch, stopped, async || {
            let result = run_round(
                &mut queue,
                &mut delivery,
                &TokioClock,
                edition == Edition::Academy,
                batch,
                Duration::from_secs(240),
                timeout,
            )
            .await;
            if let Ok(c) = &result {
                println!(
                    "{{\"status\":\"batch_complete\",\"accepted\":{},\"retry\":{},\"failed\":{},\"uncertain\":{},\"suppressed\":{},\"rpc_errors\":{}}}",
                    c.accepted, c.retry, c.failed, c.uncertain, c.suppressed, c.rpc_errors
                );
            }
            result
        })
        .await
        .is_err()
        {
            eprintln!("{{\"status\":\"rpc_unavailable\"}}");
        }
        if stop.load(std::sync::atomic::Ordering::Acquire) {
            println!("{{\"status\":\"shutdown\"}}");
            return Ok(0);
        }
        tokio::select! {
            _ = &mut shutdown => {
                println!("{{\"status\":\"shutdown\"}}");
                return Ok(0);
            }
            result = queue.wait_mail_wakeup(mail_seq, sweep) => {
                match result {
                    Ok((new_seq, _)) => mail_seq = new_seq,
                    Err(_) => {
                        tokio::select! {
                            _ = &mut shutdown => {
                                println!("{{\"status\":\"shutdown\"}}");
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

#[cfg(test)]
mod tests {
    use super::*;
    use luminovia_db::mail_notice_round::RoundCounts;

    #[tokio::test]
    async fn notices_drain_caps_at_three_full_rounds_and_stops_on_partial_or_rpc_error() {
        for (ready, expected) in [(0, 1), (9, 1), (10, 2), (19, 2), (30, 3), (90, 3)] {
            let mut rounds = 0;
            let mut remaining = ready;
            drain_rounds::<()>(
                10,
                || false,
                async || {
                    rounds += 1;
                    let accepted = remaining.min(10);
                    remaining -= accepted;
                    Ok(RoundCounts {
                        accepted,
                        ..Default::default()
                    })
                },
            )
            .await
            .unwrap();
            assert_eq!(rounds, expected, "ready={ready}");
        }
        let mut rounds = 0;
        drain_rounds::<()>(
            10,
            || false,
            async || {
                rounds += 1;
                Ok(RoundCounts {
                    accepted: 10,
                    rpc_errors: 1,
                    ..Default::default()
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(rounds, 1);

        let stopped = std::cell::Cell::new(false);
        let mut rounds = 0;
        drain_rounds::<()>(
            10,
            || stopped.get(),
            async || {
                stopped.set(true);
                rounds += 1;
                Ok(RoundCounts {
                    accepted: 10,
                    ..Default::default()
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(rounds, 1);
    }
}
