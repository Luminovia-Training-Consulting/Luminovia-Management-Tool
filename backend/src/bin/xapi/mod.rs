//! Operator-only LRS delivery. Neither command requires database access.
//! Never print credential-bearing URLs, archives or upstream error bodies.
mod delivery;
mod portal;
mod profile;
mod state;
mod windows;

use jiff::Timestamp;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
    time::Duration,
};

type Result<T> = std::result::Result<T, ()>;
fn env(key: &str) -> Result<String> {
    std::env::var(key).ok().filter(|s| !s.is_empty()).ok_or(())
}
fn flag(name: &str) -> Result<bool> {
    match std::env::var(name) {
        Err(std::env::VarError::NotPresent) => Ok(false),
        Ok(value) if value == "0" => Ok(false),
        Ok(value) if value == "1" => Ok(true),
        _ => Err(()),
    }
}
fn client(seconds: u64) -> Result<Client> {
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(seconds))
        .build()
        .map_err(|_| ())
}
fn service(value: &str) -> Result<Url> {
    let url = Url::parse(value).map_err(|_| ())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.host_str().is_none()
        || !(url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))))
    {
        return Err(());
    }
    Ok(url)
}
fn uuid(s: &str) -> bool {
    s.parse::<luminovia_backend::identifiers::UserId>().is_ok()
        && ((matches!(s.as_bytes()[14], b'1'..=b'8')
            && matches!(
                s.as_bytes()[19].to_ascii_lowercase(),
                b'8' | b'9' | b'a' | b'b'
            ))
            || s == "00000000-0000-0000-0000-000000000000"
            || s.eq_ignore_ascii_case("ffffffff-ffff-ffff-ffff-ffffffffffff"))
}
fn millis(text: &str) -> Result<i64> {
    if !text.is_ascii()
        || text.as_bytes().get(10) != Some(&b'T')
        || text.contains('[')
        || !(text.ends_with('Z')
            || text.len() >= 22
                && matches!(text.as_bytes()[text.len() - 6], b'+' | b'-')
                && text.as_bytes()[text.len() - 3] == b':')
    {
        return Err(());
    }
    text.parse::<Timestamp>()
        .map(|t| t.as_millisecond())
        .map_err(|_| ())
}
fn iso(millis: i64) -> Result<String> {
    Timestamp::from_millisecond(millis)
        .map(|t| format!("{t:.3}"))
        .map_err(|_| ())
}
fn read(path: &Path, max: usize) -> Result<Vec<u8>> {
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.read(true).open(path).map_err(|_| ())?;
    let meta = file.metadata().map_err(|_| ())?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err(());
    }
    let mut data = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| ())?;
    if data.len() != meta.len() as usize {
        return Err(());
    }
    Ok(data)
}
fn report(value: &impl Serialize) -> Result<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, value).map_err(|_| ())?;
    out.write_all(b"\n").map_err(|_| ())
}
pub(super) async fn deliver(path: &Path) -> Result<()> {
    let archive = serde_json::from_slice(&read(path, 4 * 1024 * 1024)?).map_err(|_| ())?;
    let receipt = delivery::Lrs::load()?.send(&archive).await?;
    report(&receipt)?;
    receipt.failure.is_null().then_some(()).ok_or(())
}
pub(super) async fn dispatch(config: &Path, path: &Path) -> Result<()> {
    let parent = path.parent().ok_or(())?;
    let directory = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    if directory
        .canonicalize()
        .map_err(|_| ())?
        .join(path.file_name().ok_or(())?)
        == config.canonicalize().map_err(|_| ())?
    {
        return Err(());
    }
    let courses = state::courses(config)?;
    let mut state = state::load(path)?;
    let monitor = flag("LMS_XAPI_MONITOR")?;
    let lrs = delivery::Lrs::load()?;
    let portal = portal::Portal::login().await?;
    let binding = serde_json::to_vec(&[
        portal.base.as_str().trim_end_matches('/'),
        &portal.principal,
        lrs.endpoint.as_str().trim_end_matches('/'),
        &lrs.username,
    ])
    .map_err(|_| ())?;
    let destination = luminovia_backend::hex::encode_lower(&Sha256::digest(&binding));
    if state
        .destination
        .as_ref()
        .is_some_and(|old| old != &destination)
    {
        return Err(());
    }
    let adopt =
        state.destination.is_none() && (!state.courses.is_empty() || !state.pending.is_empty());
    state.destination = Some(destination);
    if adopt {
        if !flag("LMS_XAPI_ADOPT_LEGACY_CHECKPOINT")? {
            return Err(());
        }
        state::save(path, &state)?;
    }
    let mut reports = windows::dispatch(
        &courses,
        &mut state,
        path,
        &portal,
        &lrs,
        Timestamp::now().as_millisecond(),
    )
    .await?;
    if monitor {
        for row in &mut reports {
            row.monitor_failed = portal.monitor(row).await.is_err();
        }
    }
    report(&reports)?;
    reports
        .iter()
        .all(|r| r.failure.is_null() && !r.monitor_failed)
        .then_some(())
        .ok_or(())
}
