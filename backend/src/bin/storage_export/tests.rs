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
