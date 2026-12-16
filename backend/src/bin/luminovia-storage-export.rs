//! Read a single retained file from inside the dedicated Storage container.
//! The private credential is inherited locally. Only object bytes cross stdout.
#[path = "storage_export/http.rs"]
mod http;
#[cfg(test)]
#[path = "storage_export/tests.rs"]
mod tests;

use luminovia_backend::identifiers::canonical_uuid;
use std::{net::Ipv4Addr, process::ExitCode, time::Duration};
use tokio::io::AsyncWriteExt;

fn object_path(path: &str) -> bool {
    let mut parts = path.split('/');
    (0..3).all(|_| parts.next().is_some_and(canonical_uuid)) && parts.next().is_none()
}

async fn run() -> Result<(), ()> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or(())?.into_string().map_err(|_| ())?;
    if args.next().is_some() || !object_path(&path) {
        return Err(());
    }
    let key = std::env::var("SERVICE_KEY").map_err(|_| ())?;
    if key.is_empty() || key.len() > 16384 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(());
    }
    let mut out = tokio::io::BufWriter::with_capacity(64 * 1024, tokio::io::stdout());
    http::download((Ipv4Addr::LOCALHOST, 5000).into(), &path, &key, &mut out).await?;
    out.flush().await.map_err(|_| ())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match tokio::time::timeout(Duration::from_secs(300), run()).await {
        Ok(Ok(())) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

#[test]
fn accepts_only_three_canonical_uuid_segments() {
    let id = "11b11111-2222-4333-8444-555555555555";
    let good = format!("{id}/{id}/{id}");
    assert!(object_path(&good));
    for other in [
        good.to_uppercase(),
        format!("{good}/"),
        format!("/{good}"),
        format!("{good}?x"),
        format!("{id}/{id}"),
        format!("../{id}/{id}"),
        format!("{id}/%2f/{id}"),
        format!("{good}\r\n"),
    ] {
        assert!(!object_path(&other));
    }
}
