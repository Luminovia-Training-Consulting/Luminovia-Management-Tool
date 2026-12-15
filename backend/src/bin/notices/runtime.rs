use jiff::{Timestamp, tz::TimeZone};
use std::{env, io, path::Path, time::Duration};
#[path = "../common/credential.rs"]
mod credential;
#[path = "../common/mail_delivery.rs"]
mod mail_delivery;
use luminovia_backend::{
    mail_notice_assembly::{Edition, PortalOrigin},
    mail_notice_delivery::{MailDeliveryConfig, MailNoticeDelivery},
    mail_notice_queue::MailNoticeQueue,
    mail_notice_relay::ProtectedMailRelay,
    mail_notice_round::{TokioClock, run_round},
};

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
fn date() -> String {
    Timestamp::now()
        .to_zoned_datetime(TimeZone::UTC)
        .strftime("%a, %d %b %Y %H:%M:%S +0000")
        .to_string()
}
pub async fn main() -> i32 {
    let mut run = false;
    let mut check = false;
    let mut watch = false;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--run" if !run => run = true,
            "--check" if !check => check = true,
            "--watch-academy" if !watch => watch = true,
            _ => {
                eprintln!("invalid arguments");
                return 2;
            }
        }
    }
    if run && check || watch && !run {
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
    match execute(run, check, watch).await {
        Ok(code) => code,
        Err(_) => {
            eprintln!("{{\"status\":\"configuration_invalid\"}}");
            2
        }
    }
}
async fn execute(run: bool, check: bool, watch: bool) -> io::Result<i32> {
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
    if watch && (!run || edition != Edition::Academy) {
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
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let shutdown = async {
        tokio::select! {
            _ = terminate.recv() => {},
            _ = interrupt.recv() => {},
        }
    };
    tokio::pin!(shutdown);
    loop {
        // A signal received during the previous idle wait prevents another
        // lease round from starting. Once a round starts, let it settle every
        // lease it acquired before honoring shutdown.
        if tokio::select! {
            biased;
            _ = &mut shutdown => true,
            _ = std::future::ready(()) => false,
        } {
            println!("{{\"status\":\"shutdown\"}}");
            return Ok(0);
        }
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
                if !watch {
                    return Ok(i32::from(
                        c.retry + c.failed + c.uncertain + c.rpc_errors > 0,
                    ));
                }
            }
            Err(_) => {
                eprintln!("{{\"status\":\"rpc_unavailable\"}}");
                if !watch {
                    return Ok(1);
                }
            }
        }
        tokio::select! {
            _ = &mut shutdown => {
                println!("{{\"status\":\"shutdown\"}}");
                return Ok(0);
            }
            _ = tokio::time::sleep(Duration::from_secs(60)) => {}
        }
    }
}
