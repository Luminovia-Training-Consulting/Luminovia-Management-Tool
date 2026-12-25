//! Read a single retained file from inside the dedicated Storage container.
//! The private credential is inherited locally. Only object bytes cross stdout.
mod http {
    //! One direct HTTP/1 connection inside Storage's network namespace. The
    //! approved digest covers the original bytes, including any content coding.
    use http_body_util::{BodyExt, Empty};
    use hyper::{
        Request, StatusCode,
        body::{Body, Bytes},
        client::conn::http1,
        header::{self, HeaderValue},
    };
    use hyper_util::rt::TokioIo;
    use luminovia_domain::upload_policy::MAX_FILE_SIZE;
    use std::{net::SocketAddr, time::Duration};
    use tokio::{
        io::{AsyncWrite, AsyncWriteExt},
        net::TcpStream,
        task::JoinSet,
        time::timeout,
    };

    pub(super) const IDLE: Duration = Duration::from_secs(15);
    const MAX_TRANSFER_AGE: Duration = Duration::from_secs(270);

    fn remaining_budget(
        deadline: tokio::time::Instant,
        last_progress: tokio::time::Instant,
        idle: Duration,
    ) -> Result<Duration, ()> {
        let now = tokio::time::Instant::now();
        let age_left = deadline.checked_duration_since(now).ok_or(())?;
        let idle_left = idle
            .checked_sub(now.saturating_duration_since(last_progress))
            .ok_or(())?;
        let budget = age_left.min(idle_left);
        if budget.is_zero() {
            return Err(());
        }
        Ok(budget)
    }

    async fn timed_until<T, E>(
        deadline: tokio::time::Instant,
        last_progress: tokio::time::Instant,
        idle: Duration,
        io: impl Future<Output = Result<T, E>>,
    ) -> Result<T, ()> {
        let budget = remaining_budget(deadline, last_progress, idle)?;
        timeout(budget, io).await.map_err(|_| ())?.map_err(|_| ())
    }

    pub(super) async fn download(
        addr: SocketAddr,
        path: &str,
        key: &str,
        out: &mut (impl AsyncWrite + Unpin),
    ) -> Result<(), ()> {
        download_with_timeouts(addr, path, key, out, IDLE, MAX_TRANSFER_AGE).await
    }

    pub(super) async fn download_with_timeouts(
        addr: SocketAddr,
        path: &str,
        key: &str,
        out: &mut (impl AsyncWrite + Unpin),
        idle: Duration,
        max_age: Duration,
    ) -> Result<(), ()> {
        if !addr.ip().is_loopback() || key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(());
        }
        let mut bearer = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| ())?;
        bearer.set_sensitive(true);
        let request = Request::get(format!("/object/authenticated/portal-clean/{path}"))
            .header(header::HOST, "127.0.0.1:5000")
            .header(header::AUTHORIZATION, bearer)
            .header(header::CONNECTION, "close")
            .body(Empty::<Bytes>::new())
            .map_err(|_| ())?;

        let deadline = tokio::time::Instant::now() + max_age;
        let socket = timed_until(
            deadline,
            tokio::time::Instant::now(),
            idle,
            TcpStream::connect(addr),
        )
        .await?;
        let (mut sender, connection) = timed_until(
            deadline,
            tokio::time::Instant::now(),
            idle,
            http1::handshake(TokioIo::new(socket)),
        )
        .await?;
        // Dropping the set also cancels the driver on errors and outer timeouts.
        let mut driver = JoinSet::new();
        driver.spawn(connection);
        let response = timed_until(
            deadline,
            tokio::time::Instant::now(),
            idle,
            sender.send_request(request),
        )
        .await?;
        if response.status() != StatusCode::OK
            || response.headers().contains_key(header::CONTENT_RANGE)
        {
            return Err(());
        }

        let mut body = response.into_body();
        let declared = body.size_hint().exact();
        let limit = MAX_FILE_SIZE as u64;
        if declared.is_some_and(|size| !(1..=limit).contains(&size)) {
            return Err(());
        }

        let mut total = 0_u64;
        let mut last_progress = tokio::time::Instant::now();
        loop {
            let budget = remaining_budget(deadline, last_progress, idle)?;
            let Some(frame) = timeout(budget, body.frame()).await.map_err(|_| ())? else {
                break;
            };
            let frame = frame.map_err(|_| ())?;
            if let Some(data) = frame.data_ref() {
                if data.is_empty() {
                    // Empty data frames must not reset the stall watchdog.
                    continue;
                }
                if data.len() as u64 > limit - total {
                    return Err(());
                }
                timed_until(deadline, last_progress, idle, out.write_all(data)).await?;
                total += data.len() as u64;
                last_progress = tokio::time::Instant::now();
            } else if frame
                .trailers_ref()
                .is_some_and(|h| h.contains_key(header::CONTENT_RANGE))
            {
                return Err(());
            }
        }
        if total == 0 || declared.is_some_and(|size| size != total) {
            return Err(());
        }
        timed_until(deadline, last_progress, idle, out.flush()).await
    }
}
use luminovia_domain::identifiers::canonical_uuid;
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
    tokio::time::timeout(http::IDLE, out.flush())
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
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
#[cfg(test)]
mod tests {
    //! Exercise the private Storage transport without a running Supabase instance.
    use super::http::download;
    use std::time::Duration;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        time::timeout,
    };

    const PATH: &str = concat!(
        "678a5133-0800-4762-a920-41281ae18f88/",
        "3789f112-6561-4364-988e-780188801aad/",
        "3fd66507-0ada-4f34-8837-9e99b9c9b3bf"
    );
    const KEY: &str = "local.storage.fixture";

    async fn exchange(reply: &[u8], hold_open: bool) -> (Result<(), ()>, Vec<u8>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let peer = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            while !bytes.ends_with(b"\r\n\r\n") {
                assert!(bytes.len() < 4096);
                bytes.push(socket.read_u8().await.unwrap());
            }
            let request = String::from_utf8(bytes).unwrap();
            let mut lines = request.lines();
            assert_eq!(
                lines.next().unwrap(),
                format!("GET /object/authenticated/portal-clean/{PATH} HTTP/1.1")
            );
            let headers: Vec<_> = lines.filter_map(|s| s.split_once(':')).collect();
            for (name, value) in [
                ("Host", "127.0.0.1:5000"),
                ("Authorization", "Bearer local.storage.fixture"),
                ("Connection", "close"),
            ] {
                let actual: Vec<_> = headers
                    .iter()
                    .filter(|(k, _)| k.eq_ignore_ascii_case(name))
                    .map(|(_, v)| v.trim())
                    .collect();
                assert_eq!(actual, [value], "{name}");
            }
            socket.write_all(reply).await.unwrap();
            if hold_open {
                // An excessive Content-Length must fail before reading payload
                // bytes, even if the sender never closes its side.
                assert_eq!(socket.read(&mut [0]).await.unwrap(), 0);
            }
        };
        let mut output = Vec::new();
        let ((), result) = timeout(Duration::from_secs(3), async {
            tokio::join!(peer, download(addr, PATH, KEY, &mut output))
        })
        .await
        .expect("Storage client stalled");
        (result, output)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn preserves_gzip_object_bytes_instead_of_decoding_them() {
        // A valid gzip stream encoding "portal".
        let gzip = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\x03+\xc8/*I\xcc\x01\x00\xf0\x93\xae\x0b\x06\x00\x00\x00";
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
            gzip.len()
        )
        .into_bytes();
        response.extend_from_slice(gzip);
        let (result, bytes) = exchange(&response, false).await;
        result.unwrap();
        assert_eq!(bytes, gzip);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn removes_chunk_framing_but_preserves_binary_data() {
        let (result, bytes) = exchange(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\na\x00\r\n3\r\n\xffbc\r\n0\r\n\r\n",
        false,
    ).await;
        result.unwrap();
        assert_eq!(bytes, b"a\x00\xffbc");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn rejects_errors_redirects_and_partial_objects_before_writing() {
        for headers in [
            "403 Forbidden",
            "404 Not Found",
            "302 Found\r\nLocation: /another-object",
            "206 Partial Content",
            "200 OK\r\nContent-Range: bytes 0-2/9",
        ] {
            let response = format!("HTTP/1.1 {headers}\r\nContent-Length: 3\r\n\r\nbad");
            let (result, bytes) = exchange(response.as_bytes(), false).await;
            assert!(result.is_err() && bytes.is_empty(), "{headers}");
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn rejects_incomplete_and_empty_responses() {
        for reply in [
            "Content-Length: 4\r\n\r\nabc",
            "Content-Length: 0\r\n\r\n",
            "Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n",
            "Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        ] {
            let response = format!("HTTP/1.1 200 OK\r\n{reply}");
            assert!(
                exchange(response.as_bytes(), false).await.0.is_err(),
                "{reply}"
            );
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn rejects_excessive_declared_size_without_waiting_for_eof() {
        let (result, bytes) = exchange(
            b"HTTP/1.1 200 OK\r\nContent-Length: 104857601\r\n\r\n",
            true,
        )
        .await;
        assert!(result.is_err() && bytes.is_empty());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn range_in_chunk_trailers_cannot_confirm_a_complete_download() {
        let (result, _) = exchange(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTrailer: Content-Range\r\n\r\n3\r\nabc\r\n0\r\nContent-Range: bytes 0-2/9\r\n\r\n",
        false,
    ).await;
        assert!(result.is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn age_watchdog_aborts_slow_drip_transfer() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let peer = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            while !bytes.ends_with(b"\r\n\r\n") {
                bytes.push(socket.read_u8().await.unwrap());
            }
            let _ = socket
                .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
                .await;
            for _ in 0..20 {
                if socket.write_all(b"1\r\na\r\n").await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(35)).await;
            }
        });
        let mut output = Vec::new();
        let start = tokio::time::Instant::now();
        let result = super::http::download_with_timeouts(
            addr,
            PATH,
            KEY,
            &mut output,
            Duration::from_millis(200),
            Duration::from_millis(120),
        )
        .await;
        assert!(result.is_err());
        assert!(start.elapsed() < Duration::from_secs(1));
        peer.abort();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn idle_timeout_aborts_stalled_chunked_body() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let peer = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            while !bytes.ends_with(b"\r\n\r\n") {
                bytes.push(socket.read_u8().await.unwrap());
            }
            let _ = socket
                .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n")
                .await;
            tokio::time::sleep(Duration::from_secs(2)).await;
        });
        let mut output = Vec::new();
        let start = tokio::time::Instant::now();
        let result = super::http::download_with_timeouts(
            addr,
            PATH,
            KEY,
            &mut output,
            Duration::from_millis(80),
            Duration::from_secs(2),
        )
        .await;
        assert!(result.is_err());
        assert!(start.elapsed() < Duration::from_millis(600));
        peer.abort();
    }
}
