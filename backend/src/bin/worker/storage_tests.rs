//! Exercise the real Storage adapter against an isolated HTTP peer. No DB
//! connection or Supabase service key is needed to verify object integrity.
use super::super::document_http::Service;
use super::{PgConnectOptions, PgPoolOptions, Store, Worker};
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};

async fn storage(reply: &'static [u8]) -> (Service, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let root = format!("http://{}/", listener.local_addr().unwrap())
        .parse()
        .unwrap();
    let handle = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            assert!(request.len() < 4096);
            request.push(socket.read_u8().await.unwrap());
        }
        socket.write_all(reply).await.unwrap();
        if reply.ends_with(b"pending\r\n") {
            // No terminating chunk. The native reader must abort on overflow.
            let mut end = [0; 1];
            assert_eq!(socket.read(&mut end).await.unwrap(), 0);
        }
        String::from_utf8(request).unwrap()
    });
    let worker = Worker {
        store: Store::Queue(PgPoolOptions::new().connect_lazy_with(PgConnectOptions::new())),
        installation: "test".into(),
        family: "files".into(),
    };
    (
        Service {
            worker: Arc::new(worker),
            root,
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            secret: "local-fixture".to_owned().into(),
        },
        handle,
    )
}

#[tokio::test]
async fn only_the_requested_range_and_matching_digest_are_released() {
    let selected = &b"prefixabcsuffix"[6..9];
    let hash = luminovia_backend::hex::encode_lower(&Sha256::digest(selected));
    const REPLY: &[u8] =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n2\r\nbc\r\n0\r\n\r\n";
    let (service, peer) = storage(REPLY).await;
    assert_eq!(
        service
            .download("folder/file", Some(3), &hash)
            .await
            .unwrap(),
        selected
    );
    assert!(
        peer.await
            .unwrap()
            .starts_with("GET /backend/storage/v1/object/portal-clean/folder/file HTTP/1.1")
    );
    for (size, digest, expected) in [
        (3, hash.clone(), Ok(true)),
        (4, hash.clone(), Err(409)),
        (2, hash, Err(409)),
        (
            3,
            luminovia_backend::hex::encode_lower(&Sha256::digest(b"abd")),
            Err(409),
        ),
    ] {
        let (service, peer) = storage(REPLY).await;
        assert_eq!(
            service.quarantine_matches("file", size, &digest).await,
            expected
        );
        assert!(peer.await.unwrap().contains("/portal-quarantine/file "));
    }
}

#[tokio::test]
async fn overflow_aborts_an_unfinished_transfer_and_truncation_is_never_success() {
    let hash = luminovia_backend::hex::encode_lower(&Sha256::digest(b"abc"));
    for (reply, status) in [
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n7\r\npending\r\n"
                .as_slice(),
            409,
        ),
        (b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nab", 503),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 1000000000\r\n\r\n",
            409,
        ),
    ] {
        let (service, peer) = storage(reply).await;
        timeout(Duration::from_secs(3), async {
            assert_eq!(service.clean_matches("file", 3, &hash).await, Err(status));
            peer.await.unwrap();
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn retries_distinguish_missing_objects_from_bad_routes() {
    let hash = "0".repeat(64);
    for (reply, expected) in [
        (
            b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n{\"code\":\"NoSuchKey\"}"
                .as_slice(),
            Ok(false),
        ),
        (
            b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n{\"statusCode\":\"404\",\"error\":\"not_found\",\"code\":\"NoSuchKey\"}",
            Ok(false),
        ),
        (
            b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n{\"code\":\"BadRequest\"}",
            Err(503),
        ),
        (
            b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n{\"code\":\"NotFound\"}",
            Err(503),
        ),
        (
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 5000\r\n\r\n",
            Err(503),
        ),
    ] {
        let (service, peer) = storage(reply).await;
        assert_eq!(service.clean_matches("file", 3, &hash).await, expected);
        peer.await.unwrap();
    }
}
