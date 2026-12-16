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
use luminovia_backend::upload_policy::MAX_FILE_SIZE;
use std::{net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    task::JoinSet,
    time::timeout,
};

const IDLE: Duration = Duration::from_secs(15);

async fn timed<T, E>(io: impl Future<Output = Result<T, E>>) -> Result<T, ()> {
    timeout(IDLE, io).await.map_err(|_| ())?.map_err(|_| ())
}

pub(super) async fn download(
    addr: SocketAddr,
    path: &str,
    key: &str,
    out: &mut (impl AsyncWrite + Unpin),
) -> Result<(), ()> {
    if !addr.ip().is_loopback() || key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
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

    let socket = timed(TcpStream::connect(addr)).await?;
    let (mut sender, connection) = timed(http1::handshake(TokioIo::new(socket))).await?;
    // Dropping the set also cancels the driver on errors and outer timeouts.
    let mut driver = JoinSet::new();
    driver.spawn(connection);
    let response = timed(sender.send_request(request)).await?;
    if response.status() != StatusCode::OK || response.headers().contains_key(header::CONTENT_RANGE)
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
    while let Some(frame) = timeout(IDLE, body.frame()).await.map_err(|_| ())? {
        let frame = frame.map_err(|_| ())?;
        if let Some(data) = frame.data_ref() {
            if data.len() as u64 > limit - total {
                return Err(());
            }
            timed(out.write_all(data)).await?;
            total += data.len() as u64;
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
    timed(out.flush()).await
}
