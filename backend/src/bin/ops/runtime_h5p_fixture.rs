//! Loopback TLS proxy and isolated H5P origin lifecycle for browser QA.
//!
//! Ported from `scripts/testing/h5p-browser-runtime.mjs`.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use hyper::{Request, Response, StatusCode, body::Incoming, service::service_fn};
use hyper_util::{
    rt::{TokioExecutor, TokioIo},
    server::conn::auto::Builder as ServerBuilder,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{
    Arc,
    atomic::{AtomicU16, Ordering},
};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::{Child, Command};
use tokio::sync::watch;

pub const H5P_SUFFIX: &str = "launch.h5p-content.test";

pub struct H5pBrowserRuntime {
    pub host: String,
    pub sample: PathBuf,
    pub certificate_pin: String,
    player_port: Arc<AtomicU16>,
    shutdown_tx: watch::Sender<bool>,
    proxy_task: Option<tokio::task::JoinHandle<()>>,
    player_child: Option<Child>,
}

fn pem_spki_to_pin(pem: &str) -> Result<String, String> {
    let mut b64 = String::new();
    let mut inside = false;
    for line in pem.lines() {
        let trimmed = line.trim();
        if trimmed == "-----BEGIN PUBLIC KEY-----" {
            inside = true;
            continue;
        }
        if trimmed == "-----END PUBLIC KEY-----" {
            break;
        }
        if inside {
            b64.push_str(trimmed);
        }
    }
    if b64.is_empty() {
        return Err("missing SPKI public key PEM block".to_owned());
    }
    let der = STANDARD
        .decode(b64.as_bytes())
        .map_err(|e| format!("invalid SPKI base64: {e}"))?;
    Ok(STANDARD.encode(Sha256::digest(&der)))
}

fn run_openssl(args: &[&str]) -> Result<Vec<u8>, String> {
    let output = std::process::Command::new("openssl")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("failed to run openssl: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "openssl {} failed: {}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

async fn forward_to_h5p(
    req: Request<Incoming>,
    player_port: Arc<AtomicU16>,
    client: reqwest::Client,
) -> Response<axum::body::Body> {
    let port = player_port.load(Ordering::Acquire);
    if port == 0 {
        return Response::builder()
            .status(StatusCode::SERVICE_UNAVAILABLE)
            .body(axum::body::Body::empty())
            .unwrap_or_default();
    }
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let host_only = req
        .headers()
        .get(hyper::header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    let range = req
        .headers()
        .get(hyper::header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let method = reqwest::Method::from_bytes(req.method().as_str().as_bytes())
        .unwrap_or(reqwest::Method::GET);

    let url = format!("http://127.0.0.1:{port}{path_and_query}");
    let mut outbound = client.request(method, &url).header("host", host_only);
    if let Some(r) = range {
        outbound = outbound.header("range", r);
    }

    match outbound.send().await {
        Ok(reply) => {
            let status =
                StatusCode::from_u16(reply.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let mut builder = Response::builder().status(status);
            for (name, value) in reply.headers() {
                builder = builder.header(name.as_str(), value.as_bytes());
            }
            let stream = futures_util_stream(reply);
            builder.body(stream).unwrap_or_default()
        }
        Err(_) => Response::builder()
            .status(StatusCode::BAD_GATEWAY)
            .body(axum::body::Body::empty())
            .unwrap_or_default(),
    }
}

fn futures_util_stream(reply: reqwest::Response) -> axum::body::Body {
    let stream = futures_core_byte_stream(reply);
    axum::body::Body::from_stream(stream)
}

fn futures_core_byte_stream(
    mut reply: reqwest::Response,
) -> impl futures_core::Stream<Item = Result<bytes::Bytes, std::io::Error>> {
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    tokio::spawn(async move {
        loop {
            match reply.chunk().await {
                Ok(Some(chunk)) => {
                    if tx.send(Ok(chunk)).await.is_err() {
                        break;
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    let _ = tx.send(Err(std::io::Error::other(err))).await;
                    break;
                }
            }
        }
    });
    tokio_stream_from_rx(rx)
}

struct RxStream(tokio::sync::mpsc::Receiver<Result<bytes::Bytes, std::io::Error>>);

impl futures_core::Stream for RxStream {
    type Item = Result<bytes::Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.0.poll_recv(cx)
    }
}

fn tokio_stream_from_rx(
    rx: tokio::sync::mpsc::Receiver<Result<bytes::Bytes, std::io::Error>>,
) -> RxStream {
    RxStream(rx)
}

/// Generates a wildcard self-signed certificate, computes its SPKI pin, and binds the loopback TLS ingress.
pub async fn prepare_h5p_browser_runtime(directory: &Path) -> Result<H5pBrowserRuntime, String> {
    fs::create_dir_all(directory)
        .map_err(|e| format!("failed to create {}: {e}", directory.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("failed to secure {}: {e}", directory.display()))?;
    }

    let sample = directory.join("H5P.TrueFalse.h5p");
    let cert_path = directory.join("content.crt");
    let key_path = directory.join("content.key");
    let p12_path = directory.join("content.p12");

    let cert_str = cert_path.to_string_lossy().into_owned();
    let key_str = key_path.to_string_lossy().into_owned();
    let p12_str = p12_path.to_string_lossy().into_owned();
    let subj = format!("/CN=*.{H5P_SUFFIX}");
    let san = format!("subjectAltName=DNS:*.{H5P_SUFFIX}");

    run_openssl(&[
        "req", "-newkey", "rsa:2048", "-x509", "-nodes", "-days", "1", "-subj", &subj, "-addext",
        &san, "-keyout", &key_str, "-out", &cert_str,
    ])?;

    let pubkey_pem = String::from_utf8(run_openssl(&[
        "x509", "-in", &cert_str, "-pubkey", "-noout",
    ])?)
    .map_err(|e| format!("invalid openssl pubkey output: {e}"))?;
    let certificate_pin = pem_spki_to_pin(&pubkey_pem)?;

    run_openssl(&[
        "pkcs12", "-export", "-inkey", &key_str, "-in", &cert_str, "-out", &p12_str, "-passout",
        "pass:",
    ])?;
    let p12_bytes = fs::read(&p12_path).map_err(|e| format!("failed to read PKCS12: {e}"))?;
    let identity = native_tls::Identity::from_pkcs12(&p12_bytes, "")
        .map_err(|e| format!("failed to load TLS identity: {e}"))?;
    let tls_acceptor = tokio_native_tls::TlsAcceptor::from(
        native_tls::TlsAcceptor::new(identity)
            .map_err(|e| format!("failed to create TLS acceptor: {e}"))?,
    );

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|e| format!("failed to bind H5P TLS ingress: {e}"))?;
    let ingress_port = listener
        .local_addr()
        .map_err(|e| format!("failed to inspect H5P ingress port: {e}"))?
        .port();
    let host = format!("{H5P_SUFFIX}:{ingress_port}");

    let player_port = Arc::new(AtomicU16::new(0));
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("failed to build H5P proxy HTTP client: {e}"))?;

    let port_ref = player_port.clone();
    let proxy_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => break,
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else { break; };
                    let acceptor = tls_acceptor.clone();
                    let port_ref = port_ref.clone();
                    let client = client.clone();
                    let mut conn_shutdown = shutdown_rx.clone();
                    tokio::spawn(async move {
                        let Ok(tls_stream) = acceptor.accept(stream).await else { return; };
                        let io = TokioIo::new(tls_stream);
                        let svc = service_fn(move |req| {
                            let port_ref = port_ref.clone();
                            let client = client.clone();
                            async move {
                                Ok::<_, std::convert::Infallible>(
                                    forward_to_h5p(req, port_ref, client).await,
                                )
                            }
                        });
                        let builder = ServerBuilder::new(TokioExecutor::new());
                        let conn = builder.serve_connection(io, svc);
                        tokio::pin!(conn);
                        tokio::select! {
                            _ = conn.as_mut() => {}
                            _ = conn_shutdown.changed() => {}
                        }
                    });
                }
            }
        }
    });

    Ok(H5pBrowserRuntime {
        host,
        sample,
        certificate_pin,
        player_port,
        shutdown_tx,
        proxy_task: Some(proxy_task),
        player_child: None,
    })
}

impl H5pBrowserRuntime {
    /// Launches `luminovia-h5p` and waits up to 10s for its loopback port readiness line.
    pub async fn start(
        &mut self,
        h5p_binary: &Path,
        assets: &Path,
        portal_origin: &str,
    ) -> Result<(), String> {
        let mut cmd = Command::new(h5p_binary);
        cmd.env_clear()
            .env("PORTAL_TEST_MODE", "1")
            .env("LUMINOVIA_H5P_ROOT", assets)
            .env("LUMINOVIA_H5P_PORT", "0")
            .env("LUMINOVIA_H5P_PORTAL_ORIGIN", portal_origin)
            .env("LUMINOVIA_H5P_CONTENT_HOST_SUFFIX", H5P_SUFFIX)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn luminovia-h5p: {e}"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "luminovia-h5p missing stdout pipe".to_owned())?;
        let mut lines = BufReader::new(stdout).lines();

        let ready = tokio::time::timeout(Duration::from_secs(10), async {
            match lines.next_line().await {
                Ok(Some(line)) => {
                    if let Some(port_str) =
                        line.strip_prefix("Isolated H5P runtime listening on loopback port ")
                        && let Ok(port) = port_str.trim().parse::<u16>()
                        && port > 0
                    {
                        return Ok(port);
                    }
                    Err("Unexpected isolated H5P runtime readiness response".to_owned())
                }
                Ok(None) => {
                    let status = child.wait().await.ok().and_then(|s| s.code());
                    Err(format!(
                        "Isolated H5P process exited with status {status:?}"
                    ))
                }
                Err(e) => Err(format!("Failed reading H5P readiness: {e}")),
            }
        })
        .await
        .map_err(|_| "Timed out waiting for isolated H5P runtime readiness".to_owned())??;

        self.player_port.store(ready, Ordering::Release);
        self.player_child = Some(child);
        Ok(())
    }

    pub async fn close(&mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(task) = self.proxy_task.take() {
            let _ = task.await;
        }
        if let Some(mut child) = self.player_child.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_spki_pin_from_pem() {
        // DER of "test" base64-encoded inside SPKI PEM wrapper
        let pem = "-----BEGIN PUBLIC KEY-----\ndGVzdA==\n-----END PUBLIC KEY-----\n";
        let expected = STANDARD.encode(Sha256::digest(b"test"));
        assert_eq!(pem_spki_to_pin(pem).unwrap(), expected);
        assert!(pem_spki_to_pin("invalid").is_err());
    }
}
