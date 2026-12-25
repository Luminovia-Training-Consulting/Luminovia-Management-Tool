//! Protected same-network SMTP ingress connector for notification mail.
//!
//! Ops reaches the local mail relay at `127.0.0.1:2526`. Academy resolves only
//! the fixed Docker service `mail-relay:2526`; its worker must run on the
//! isolated trusted Docker network shared with that relay. This connector does
//! not select a provider, configure outbound TLS, or accept a caller-supplied
//! host. It bounds name resolution plus connection setup, and wraps the
//! connected stream with independent read and write-operation timers.

use std::{
    future::Future,
    io,
    net::{Ipv4Addr, SocketAddr},
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
    time::{Sleep, sleep, timeout},
};

use crate::{
    mail_notice_assembly::Edition,
    mail_notice_delivery::{ConnectFailure, MailStreamConnector},
};

const RELAY_PORT: u16 = 2526;
const MAX_TIMEOUT: Duration = Duration::from_secs(20);
// Exceeds relay/inbound DELIVERY_TIMEOUT (70s) so post-DATA waits do not close early.
const RELAY_REPLY_TIMEOUT: Duration = Duration::from_secs(75);

/// A fixed-edition connector. No address or DNS name is configurable.
pub struct ProtectedMailRelay {
    edition: Edition,
}

impl ProtectedMailRelay {
    pub fn new(edition: Edition) -> Self {
        Self { edition }
    }

    fn endpoint(&self) -> RelayEndpoint {
        match self.edition {
            Edition::Standard => {
                RelayEndpoint::Localhost(SocketAddr::from((Ipv4Addr::LOCALHOST, RELAY_PORT)))
            }
            Edition::Academy => RelayEndpoint::DockerService("mail-relay", RELAY_PORT),
        }
    }
}

enum RelayEndpoint {
    Localhost(SocketAddr),
    DockerService(&'static str, u16),
}

impl MailStreamConnector for ProtectedMailRelay {
    type Stream = TimedStream<TcpStream>;

    async fn connect(&mut self, per_io_timeout: Duration) -> Result<Self::Stream, ConnectFailure> {
        if per_io_timeout.is_zero() || per_io_timeout > MAX_TIMEOUT {
            return Err(ConnectFailure::RelayConfiguration);
        }
        let endpoint = self.endpoint();
        let stream = bounded_connect(per_io_timeout, async move {
            match endpoint {
                RelayEndpoint::Localhost(address) => TcpStream::connect(address).await,
                RelayEndpoint::DockerService(host, port) => TcpStream::connect((host, port)).await,
            }
        })
        .await?;
        Ok(TimedStream::with_timeouts(
            stream,
            per_io_timeout.max(RELAY_REPLY_TIMEOUT),
            per_io_timeout,
        ))
    }
}

async fn bounded_connect<F, S>(duration: Duration, connect: F) -> Result<S, ConnectFailure>
where
    F: Future<Output = io::Result<S>>,
{
    match timeout(duration, connect).await {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(_)) | Err(_) => Err(ConnectFailure::Connection),
    }
}

/// A stream with one timer for reads and a separate shared timer for write,
/// flush, and shutdown. A successful operation clears its direction's timer,
/// so the limit applies to contiguous pending time, not total message length.
pub struct TimedStream<S> {
    inner: S,
    read_timeout: Duration,
    write_timeout: Duration,
    read_timer: Option<Pin<Box<Sleep>>>,
    write_timer: Option<Pin<Box<Sleep>>>,
}

impl<S> TimedStream<S> {
    pub fn new(inner: S, timeout: Duration) -> Self {
        Self::with_timeouts(inner, timeout, timeout)
    }

    pub fn with_timeouts(inner: S, read_timeout: Duration, write_timeout: Duration) -> Self {
        Self {
            inner,
            read_timeout,
            write_timeout,
            read_timer: None,
            write_timer: None,
        }
    }
}

fn pending_timed_out(
    timer: &mut Option<Pin<Box<Sleep>>>,
    duration: Duration,
    cx: &mut Context<'_>,
) -> bool {
    let timer = timer.get_or_insert_with(|| Box::pin(sleep(duration)));
    timer.as_mut().poll(cx).is_ready()
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "relay I/O deadline elapsed")
}

impl<S: AsyncRead + Unpin> AsyncRead for TimedStream<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        match Pin::new(&mut this.inner).poll_read(cx, buffer) {
            Poll::Ready(result) => {
                this.read_timer = None;
                Poll::Ready(result)
            }
            Poll::Pending if pending_timed_out(&mut this.read_timer, this.read_timeout, cx) => {
                this.read_timer = None;
                Poll::Ready(Err(timed_out()))
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for TimedStream<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        match Pin::new(&mut this.inner).poll_write(cx, buffer) {
            Poll::Ready(result) => {
                this.write_timer = None;
                Poll::Ready(result)
            }
            Poll::Pending if pending_timed_out(&mut this.write_timer, this.write_timeout, cx) => {
                this.write_timer = None;
                Poll::Ready(Err(timed_out()))
            }
            Poll::Pending => Poll::Pending,
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        match Pin::new(&mut this.inner).poll_flush(cx) {
            Poll::Ready(result) => {
                this.write_timer = None;
                Poll::Ready(result)
            }
            Poll::Pending if pending_timed_out(&mut this.write_timer, this.write_timeout, cx) => {
                this.write_timer = None;
                Poll::Ready(Err(timed_out()))
            }
            Poll::Pending => Poll::Pending,
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        match Pin::new(&mut this.inner).poll_shutdown(cx) {
            Poll::Ready(result) => {
                this.write_timer = None;
                Poll::Ready(result)
            }
            Poll::Pending if pending_timed_out(&mut this.write_timer, this.write_timeout, cx) => {
                this.write_timer = None;
                Poll::Ready(Err(timed_out()))
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::time::Instant;

    #[test]
    fn edition_selects_only_the_legacy_protected_ingresses() {
        let ops = ProtectedMailRelay::new(Edition::Standard);
        assert!(matches!(ops.endpoint(), RelayEndpoint::Localhost(address)
            if address == SocketAddr::from((Ipv4Addr::LOCALHOST, RELAY_PORT))));
        let academy = ProtectedMailRelay::new(Edition::Academy);
        assert!(matches!(
            academy.endpoint(),
            RelayEndpoint::DockerService("mail-relay", RELAY_PORT)
        ));
    }

    #[tokio::test]
    async fn bounds_connection_future_including_resolution() {
        let error = bounded_connect(
            Duration::from_millis(20),
            std::future::pending::<io::Result<()>>(),
        )
        .await
        .unwrap_err();
        assert!(matches!(error, ConnectFailure::Connection));
    }

    #[tokio::test]
    async fn read_timeout_resets_after_successful_progress() {
        let (client, mut peer) = tokio::io::duplex(8);
        let duration = Duration::from_millis(120);
        let mut client = TimedStream::new(client, duration);
        let mut byte = [0; 1];

        let mut first_read = Box::pin(client.read(&mut byte));
        tokio::select! {
            result = &mut first_read => panic!("empty duplex unexpectedly completed: {result:?}"),
            () = tokio::time::sleep(duration / 3) => {}
        }
        peer.write_all(b"a").await.unwrap();
        assert_eq!(first_read.await.unwrap(), 1);
        assert_eq!(&byte, b"a");

        // The first timer has expired by now. A later pending read must start
        // a new full interval instead of inheriting that expired deadline.
        tokio::time::sleep(duration * 2).await;
        let started = Instant::now();
        let error = tokio::time::timeout(duration * 4, client.read(&mut byte))
            .await
            .expect("the read-operation timer should fire")
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() >= duration / 2);
    }

    #[tokio::test]
    async fn pending_read_and_full_duplex_write_timeout() {
        let (client, _peer) = tokio::io::duplex(1);
        let duration = Duration::from_millis(30);
        let mut client = TimedStream::new(client, duration);
        let mut byte = [0; 1];
        let error = tokio::time::timeout(duration * 4, client.read(&mut byte))
            .await
            .expect("the adapter's read timeout should fire")
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);

        client.write_all(b"x").await.unwrap();
        let error = tokio::time::timeout(duration * 4, client.write_all(b"y"))
            .await
            .expect("the adapter's write timeout should fire")
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }

    #[tokio::test]
    async fn write_timer_resets_after_successful_write() {
        let (client, mut peer) = tokio::io::duplex(1);
        let duration = Duration::from_millis(120);
        let mut client = TimedStream::new(client, duration);
        client.write_all(b"a").await.unwrap();

        let mut first_pending_write = Box::pin(client.write_all(b"b"));
        tokio::select! {
            result = &mut first_pending_write => panic!("full duplex unexpectedly accepted write: {result:?}"),
            () = tokio::time::sleep(duration / 3) => {}
        }
        let mut first = [0; 1];
        peer.read_exact(&mut first).await.unwrap();
        assert_eq!(&first, b"a");
        first_pending_write.await.unwrap();

        // Ensure the initial pending timer would have expired before the next
        // operation. A fresh pending write must still get its full interval.
        tokio::time::sleep(duration * 2).await;
        let started = Instant::now();
        let mut second_pending_write = Box::pin(client.write_all(b"c"));
        tokio::select! {
            result = &mut second_pending_write => panic!("full duplex unexpectedly accepted write: {result:?}"),
            () = tokio::time::sleep(duration / 3) => {}
        }
        let error = tokio::time::timeout(duration * 4, second_pending_write)
            .await
            .expect("the write-operation timer should fire")
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() >= duration / 2);
    }

    struct PendingWriteControl;

    impl AsyncRead for PendingWriteControl {
        fn poll_read(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            _buffer: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    impl AsyncWrite for PendingWriteControl {
        fn poll_write(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buffer: &[u8],
        ) -> Poll<io::Result<usize>> {
            Poll::Ready(Ok(buffer.len()))
        }

        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Pending
        }

        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Pending
        }
    }

    #[tokio::test]
    async fn pending_flush_and_shutdown_are_bounded() {
        let duration = Duration::from_millis(40);
        let mut stream = TimedStream::new(PendingWriteControl, duration);

        let error = tokio::time::timeout(duration * 4, stream.flush())
            .await
            .expect("the flush-operation timer should fire")
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);

        let error = tokio::time::timeout(duration * 4, stream.shutdown())
            .await
            .expect("the shutdown-operation timer should fire")
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }

    #[tokio::test]
    async fn independent_read_and_write_timeouts_preserve_post_data_reply_window() {
        assert!(RELAY_REPLY_TIMEOUT > Duration::from_secs(70));
        assert!(RELAY_REPLY_TIMEOUT > MAX_TIMEOUT);

        let (client, _peer) = tokio::io::duplex(1);
        let mut stream = TimedStream::with_timeouts(
            client,
            Duration::from_millis(120),
            Duration::from_millis(25),
        );
        stream.write_all(b"x").await.unwrap();
        let write_err = tokio::time::timeout(Duration::from_millis(90), stream.write_all(b"y"))
            .await
            .expect("short write timeout should fire before read timeout")
            .unwrap_err();
        assert_eq!(write_err.kind(), io::ErrorKind::TimedOut);

        let mut buf = [0u8; 1];
        let started = Instant::now();
        let read_err = tokio::time::timeout(Duration::from_millis(300), stream.read(&mut buf))
            .await
            .expect("longer read timeout should fire")
            .unwrap_err();
        assert_eq!(read_err.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() >= Duration::from_millis(80));
    }
}
