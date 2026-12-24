//! Bounded Linux HTTP ingress over a caller-bound private Unix socket.
//! The caller remains responsible for creating, securing, and removing it.
//! Any later explicit gateway deployment must prove that its usable header
//! and request buffering limits support these ingress bounds.

#[cfg(target_os = "linux")]
use std::{future::Future, path::Path, time::Duration};

#[cfg(target_os = "linux")]
use tokio::{net::UnixListener, task::JoinSet, time::timeout};

#[cfg(target_os = "linux")]
use zeroize::Zeroizing;

#[cfg(target_os = "linux")]
use crate::website_enquiry_worker;
#[cfg(target_os = "linux")]
use luminovia_db::website_enquiry_http::{self, Configuration};
#[cfg(target_os = "linux")]
use luminovia_domain::hex::is_hex_key64;

const MAX_CONNECTIONS: usize = 8;
const CONNECTION_LIFETIME: Duration = Duration::from_secs(30);
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_HEADERS: usize = 100;

/// Serve the already-bound ingress socket until `shutdown` resolves.
/// `worker_socket` and `worker_uid` must come from independently trusted
/// provisioning. Ownership of `ipc_key` transfers to this server and it is
/// zeroized when the server and its connection tasks finish.
#[cfg(target_os = "linux")]
pub async fn serve<F>(
    listener: UnixListener,
    configuration: Configuration,
    worker_socket: &Path,
    worker_uid: u32,
    ipc_key: Zeroizing<Vec<u8>>,
    shutdown: F,
) -> Result<(), &'static str>
where
    F: Future<Output = ()> + Send,
{
    if !website_enquiry_http::valid_configuration(&configuration)
        || worker_uid == 0
        || !worker_socket.is_absolute()
        || !is_hex_key64(&ipc_key)
    {
        return Err("website enquiry listener configuration is invalid");
    }

    let path = worker_socket.to_owned();
    let key = std::sync::Arc::new(ipc_key);
    let app = website_enquiry_http::routes(configuration, move |sender, submission, payload| {
        let path = path.clone();
        let key = key.clone();
        async move {
            website_enquiry_worker::receive_website_enquiry_unix(
                &path,
                worker_uid,
                key.as_slice(),
                &sender,
                &submission,
                &payload,
            )
            .await
        }
    });
    let mut tasks = JoinSet::new();
    let mut shutdown = Box::pin(shutdown);
    let mut accept_failed = false;
    loop {
        tokio::select! { biased;
            _ = &mut shutdown => break,
            completed = tasks.join_next(), if !tasks.is_empty() => { let _ = completed; }
            accepted = listener.accept() => {
                let Ok((stream, _peer)) = accepted else { accept_failed = true; break; };
                if tasks.len() >= MAX_CONNECTIONS { drop(stream); continue; }
                let app = app.clone();
                tasks.spawn(async move {
                    let service = hyper_util::service::TowerToHyperService::new(app);
                    let connection = hyper::server::conn::http1::Builder::new()
                        .keep_alive(false)
                        .timer(hyper_util::rt::TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(3))
                        .max_headers(MAX_HEADERS)
                        .max_header_size(MAX_HEADER_BYTES)
                        .max_buf_size(MAX_HEADER_BYTES)
                        .serve_connection(hyper_util::rt::TokioIo::new(stream), service);
                    let _ = timeout(CONNECTION_LIFETIME, connection).await;
                });
            }
        }
    }
    drop(listener);
    // Admitted connections own their existing 30-second bounded lifetime.
    // Stop accepting immediately, then let those tasks finish or time out.
    while tasks.join_next().await.is_some() {}
    if accept_failed {
        Err("website enquiry listener accept failed")
    } else {
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::Sha256;
    use std::{
        os::unix::fs::DirBuilderExt,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::UnixStream,
        sync::oneshot,
    };

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            loop {
                let path = std::env::temp_dir().join(format!(
                    "luminovia-enquiry-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                let mut builder = std::fs::DirBuilder::new();
                builder.mode(0o700);
                match builder.create(&path) {
                    Ok(()) => return Self(path),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("fixture directory creation failed: {e}"),
                }
            }
        }
        fn socket(&self) -> PathBuf {
            self.0.join("ingress.sock")
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn config(enabled: bool) -> Configuration {
        Configuration {
            enabled,
            integration_token: token().into(),
            website_origin: "https://example.invalid".into(),
            privacy_notice_version: "fictional-v1".into(),
        }
    }
    fn key() -> Zeroizing<Vec<u8>> {
        Zeroizing::new(b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_vec())
    }
    fn token() -> &'static str {
        "fictional-integration-token-0123456789-abcdefgh"
    }
    fn mac(key: &[u8], domain: u8, challenge: &[u8], body: &[u8]) -> Hmac<Sha256> {
        let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(key) else {
            panic!("HMAC-SHA256 accepts any key length");
        };
        mac.update(&[domain]);
        mac.update(b"entry");
        mac.update(challenge);
        mac.update(body);
        mac
    }
    fn current_uid() -> u32 {
        let Ok(output) = std::process::Command::new("id").arg("-u").output() else {
            panic!("failed to run id -u");
        };
        let Ok(text) = String::from_utf8(output.stdout) else {
            panic!("id -u returned non-UTF-8 output");
        };
        let Ok(uid) = text.trim().parse() else {
            panic!("id -u returned invalid integer");
        };
        uid
    }
    fn enquiry_body() -> String {
        serde_json::json!({"submission_id":"11111111-1111-4111-8111-111111111111","company_name":"Fictional Academy","contact_name":"Fictional Contact","email":"contact@example.invalid","phone":"","topic":"Fictional training","message":"Fictional enquiry","preferred_dates":"","duration":"2 days","delivery_type":"online","time_zone":"Europe/Berlin","locale":"en","privacy_notice_version":"fictional-v1","consent":true,"website":""}).to_string()
    }
    async fn post(socket: &Path, body: &[u8], auth: &str) -> Vec<u8> {
        let Ok(mut stream) = UnixStream::connect(socket).await else {
            panic!("failed to connect to unix socket");
        };
        let request = format!(
            "POST /functions/v1/website-enquiries HTTP/1.1\r\nHost: local\r\nContent-Type: application/json\r\nOrigin: https://example.invalid\r\nx-luminovia-integration-token: {auth}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        if let Err(err) = stream.write_all(request.as_bytes()).await {
            panic!("failed to write request headers: {err}");
        }
        if let Err(err) = stream.write_all(body).await {
            panic!("failed to write request body: {err}");
        }
        let mut response = Vec::new();
        match tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut response)).await
        {
            Ok(Ok(_)) => response,
            Ok(Err(err)) => panic!("failed to read response: {err}"),
            Err(err) => panic!("timed out reading response: {err}"),
        }
    }

    #[tokio::test]
    async fn refuses_disabled_configuration_before_accepting() {
        let fixture = Fixture::new();
        let listener = UnixListener::bind(fixture.socket()).unwrap();
        assert!(
            serve(
                listener,
                config(false),
                Path::new("/tmp/worker.sock"),
                1000,
                key(),
                async {}
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn rejects_invalid_auth_without_contacting_missing_worker() {
        let fixture = Fixture::new();
        let listener = UnixListener::bind(fixture.socket()).unwrap();
        let (stop, shutdown) = oneshot::channel();
        let worker = fixture.0.join("worker.sock");
        let worker_listener = UnixListener::bind(&worker).unwrap();
        let worker_probe = tokio::spawn(async move {
            tokio::time::timeout(Duration::from_millis(500), worker_listener.accept()).await
        });
        let server = tokio::spawn(async move {
            serve(listener, config(true), &worker, 1000, key(), async {
                let _ = shutdown.await;
            })
            .await
        });
        let mut client = UnixStream::connect(fixture.socket()).await.unwrap();
        client.write_all(b"POST /functions/v1/website-enquiries HTTP/1.1\r\nHost: local\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}\r\n").await.unwrap();
        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), client.read_to_end(&mut response))
            .await
            .unwrap()
            .unwrap();
        assert!(response.starts_with(b"HTTP/1.1 401"));
        assert!(
            worker_probe.await.unwrap().is_err(),
            "invalid auth must not connect to the worker"
        );
        let _ = stop.send(());
        assert!(server.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn drops_connections_over_cap_and_drains_on_shutdown() {
        let fixture = Fixture::new();
        let listener = UnixListener::bind(fixture.socket()).unwrap();
        let (stop, shutdown) = oneshot::channel();
        let worker = fixture.0.join("worker.sock");
        let server = tokio::spawn(async move {
            serve(listener, config(true), &worker, 1000, key(), async {
                let _ = shutdown.await;
            })
            .await
        });
        let mut clients = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            clients.push(UnixStream::connect(fixture.socket()).await.unwrap());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut excess = UnixStream::connect(fixture.socket()).await.unwrap();
        let mut byte = [0];
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), excess.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        stop.send(()).unwrap();
        assert!(
            tokio::time::timeout(Duration::from_secs(4), server)
                .await
                .unwrap()
                .unwrap()
                .is_ok()
        );
        clients.clear();
    }

    #[tokio::test]
    async fn closes_idle_preheader_connection_within_header_deadline() {
        let fixture = Fixture::new();
        let listener = UnixListener::bind(fixture.socket()).unwrap();
        let (stop, shutdown) = oneshot::channel();
        let worker = fixture.0.join("worker.sock");
        let server = tokio::spawn(async move {
            serve(listener, config(true), &worker, 1000, key(), async {
                let _ = shutdown.await;
            })
            .await
        });
        let mut client = UnixStream::connect(fixture.socket()).await.unwrap();
        client.write_all(b"POST /functions/v1/").await.unwrap();
        tokio::time::sleep(Duration::from_secs(4)).await;
        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(1), client.read_to_end(&mut response))
            .await
            .unwrap()
            .unwrap();
        stop.send(()).unwrap();
        assert!(server.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn authenticated_http_reaches_worker_and_returns_receipt() {
        let uid = current_uid();
        if uid == 0 {
            return;
        }
        let fixture = Fixture::new();
        let ingress = UnixListener::bind(fixture.socket()).unwrap();
        let worker_path = fixture.0.join("worker.sock");
        let worker = UnixListener::bind(&worker_path).unwrap();
        let key_bytes = key();
        let server_key = key_bytes.clone();
        let worker_task = tokio::spawn(async move {
            let (mut stream, _) = tokio::time::timeout(Duration::from_secs(3), worker.accept())
                .await
                .unwrap()
                .unwrap();
            let challenge = [8u8; 32];
            stream.write_all(&challenge).await.unwrap();
            let mut size = [0; 4];
            stream.read_exact(&mut size).await.unwrap();
            let size = u32::from_be_bytes(size) as usize;
            let mut tag = [0; 32];
            stream.read_exact(&mut tag).await.unwrap();
            let mut request = vec![0; size];
            stream.read_exact(&mut request).await.unwrap();
            mac(&server_key, 1, &challenge, &request)
                .verify_slice(&tag)
                .unwrap();
            assert!(request.starts_with(b"receive_website_enquiry\0"));
            let reply = br#"{"data":"22222222-2222-4222-8222-222222222222","error":null}"#;
            stream
                .write_all(&(reply.len() as u32).to_be_bytes())
                .await
                .unwrap();
            stream
                .write_all(
                    &mac(&server_key, 2, &challenge, reply)
                        .finalize()
                        .into_bytes(),
                )
                .await
                .unwrap();
            stream.write_all(reply).await.unwrap();
        });
        let (stop, shutdown) = oneshot::channel();
        let owned_key = Zeroizing::new(key_bytes.to_vec());
        let server = tokio::spawn(async move {
            serve(ingress, config(true), &worker_path, uid, owned_key, async {
                let _ = shutdown.await;
            })
            .await
        });
        let response = post(&fixture.socket(), enquiry_body().as_bytes(), token()).await;
        assert!(response.starts_with(b"HTTP/1.1 202"));
        tokio::time::timeout(Duration::from_secs(3), worker_task)
            .await
            .unwrap()
            .unwrap();
        stop.send(()).unwrap();
        assert!(server.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn admitted_request_finishes_after_shutdown_signal() {
        let uid = current_uid();
        if uid == 0 {
            return;
        }
        let fixture = Fixture::new();
        let ingress = UnixListener::bind(fixture.socket()).unwrap();
        let worker_path = fixture.0.join("worker.sock");
        let worker = UnixListener::bind(&worker_path).unwrap();
        let key_bytes = key();
        let server_key = key_bytes.clone();
        let (worker_ready, worker_started) = oneshot::channel();
        let (release_worker, worker_release) = oneshot::channel();
        let worker_task = tokio::spawn(async move {
            let (mut stream, _) = tokio::time::timeout(Duration::from_secs(3), worker.accept())
                .await
                .unwrap()
                .unwrap();
            let challenge = [8u8; 32];
            stream.write_all(&challenge).await.unwrap();
            let mut size = [0; 4];
            stream.read_exact(&mut size).await.unwrap();
            let size = u32::from_be_bytes(size) as usize;
            let mut tag = [0; 32];
            stream.read_exact(&mut tag).await.unwrap();
            let mut request = vec![0; size];
            stream.read_exact(&mut request).await.unwrap();
            mac(&server_key, 1, &challenge, &request)
                .verify_slice(&tag)
                .unwrap();
            worker_ready.send(()).unwrap();
            tokio::time::timeout(Duration::from_secs(3), worker_release)
                .await
                .unwrap()
                .unwrap();
            let reply = br#"{"data":"22222222-2222-4222-8222-222222222222","error":null}"#;
            stream
                .write_all(&(reply.len() as u32).to_be_bytes())
                .await
                .unwrap();
            stream
                .write_all(
                    &mac(&server_key, 2, &challenge, reply)
                        .finalize()
                        .into_bytes(),
                )
                .await
                .unwrap();
            stream.write_all(reply).await.unwrap();
        });
        let (stop, shutdown) = oneshot::channel();
        let owned_key = Zeroizing::new(key_bytes.to_vec());
        let server = tokio::spawn(async move {
            serve(ingress, config(true), &worker_path, uid, owned_key, async {
                let _ = shutdown.await;
            })
            .await
        });
        let client = tokio::spawn({
            let socket = fixture.socket();
            async move { post(&socket, enquiry_body().as_bytes(), token()).await }
        });
        tokio::time::timeout(Duration::from_secs(3), worker_started)
            .await
            .unwrap()
            .unwrap();
        stop.send(()).unwrap();
        tokio::time::sleep(Duration::from_millis(2300)).await;
        release_worker.send(()).unwrap();
        assert!(
            tokio::time::timeout(Duration::from_secs(5), server)
                .await
                .unwrap()
                .unwrap()
                .is_ok()
        );
        let response = tokio::time::timeout(Duration::from_secs(2), client)
            .await
            .unwrap()
            .unwrap();
        assert!(response.starts_with(b"HTTP/1.1 202"));
        assert!(
            String::from_utf8_lossy(&response).contains("11111111-1111-4111-8111-111111111111")
        );
        tokio::time::timeout(Duration::from_secs(1), worker_task)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn missing_or_wrong_uid_worker_returns_fixed_unavailable() {
        let uid = current_uid();
        for wrong_uid in [false, true] {
            if wrong_uid && uid == 0 {
                continue;
            }
            let fixture = Fixture::new();
            let ingress = UnixListener::bind(fixture.socket()).unwrap();
            let worker_path = fixture.0.join("worker.sock");
            let probe = if wrong_uid {
                Some(UnixListener::bind(&worker_path).unwrap())
            } else {
                None
            };
            let probe_task = probe.map(|listener| {
                tokio::spawn(async move {
                    let (mut stream, _) =
                        tokio::time::timeout(Duration::from_secs(3), listener.accept())
                            .await
                            .unwrap()
                            .unwrap();
                    let mut byte = [0];
                    tokio::time::timeout(Duration::from_secs(1), stream.read(&mut byte))
                        .await
                        .unwrap()
                        .unwrap()
                })
            });
            let (stop, shutdown) = oneshot::channel();
            let expected = if wrong_uid {
                uid.wrapping_add(1).max(1)
            } else {
                uid.max(1)
            };
            let server = tokio::spawn(async move {
                serve(
                    ingress,
                    config(true),
                    &worker_path,
                    expected,
                    key(),
                    async {
                        let _ = shutdown.await;
                    },
                )
                .await
            });
            let response = post(&fixture.socket(), enquiry_body().as_bytes(), token()).await;
            assert!(response.starts_with(b"HTTP/1.1 503"));
            if let Some(task) = probe_task {
                assert_eq!(
                    tokio::time::timeout(Duration::from_secs(3), task)
                        .await
                        .unwrap()
                        .unwrap(),
                    0
                );
            }
            stop.send(()).unwrap();
            assert!(
                tokio::time::timeout(Duration::from_secs(3), server)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_ok()
            );
        }
    }

    #[tokio::test]
    async fn enforces_exact_24000_byte_body_limit() {
        let fixture = Fixture::new();
        let ingress = UnixListener::bind(fixture.socket()).unwrap();
        let worker = fixture.0.join("missing-worker.sock");
        let (stop, shutdown) = oneshot::channel();
        let server = tokio::spawn(async move {
            serve(ingress, config(true), &worker, 1000, key(), async {
                let _ = shutdown.await;
            })
            .await
        });
        let exact = format!("{{{}}}", " ".repeat(23_998));
        assert_eq!(exact.len(), 24_000);
        let response = post(&fixture.socket(), exact.as_bytes(), token()).await;
        assert!(response.starts_with(b"HTTP/1.1 400"));
        let too_large = format!("{{{}}} ", " ".repeat(23_998));
        assert_eq!(too_large.len(), 24_001);
        let response = post(&fixture.socket(), too_large.as_bytes(), token()).await;
        assert!(response.starts_with(b"HTTP/1.1 413"));
        stop.send(()).unwrap();
        assert!(server.await.unwrap().is_ok());
    }
}
