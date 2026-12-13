//! Restricted HTTP adapter for the private calendar snapshot RPC.

use std::{net::IpAddr, time::Duration};

use reqwest::{
    Client, Url,
    header::{AUTHORIZATION, HeaderValue},
    redirect::Policy,
};

const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub(crate) struct CalendarRpc {
    client: Client,
    endpoint: Url,
    api_key: HeaderValue,
    authorization: HeaderValue,
}

impl CalendarRpc {
    pub(crate) fn new(base: &str, key: &str) -> Result<Self, &'static str> {
        let endpoint = rpc_endpoint(base)?;
        if key.is_empty() || key.bytes().any(|byte| byte.is_ascii_control()) {
            return Err("invalid calendar RPC credentials");
        }
        let mut api_key =
            HeaderValue::from_str(key).map_err(|_| "invalid calendar RPC credentials")?;
        api_key.set_sensitive(true);
        let mut authorization = HeaderValue::from_str(&format!("Bearer {key}"))
            .map_err(|_| "invalid calendar RPC credentials")?;
        authorization.set_sensitive(true);
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|_| "could not configure calendar RPC client")?;
        Ok(Self {
            client,
            endpoint,
            api_key,
            authorization,
        })
    }

    pub(super) async fn snapshot(&self, hash: &str) -> Option<Vec<u8>> {
        if hash.len() != 64
            || !hash
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return None;
        }

        let response = self
            .client
            .post(self.endpoint.clone())
            .header("apikey", self.api_key.clone())
            .header(AUTHORIZATION, self.authorization.clone())
            .json(&serde_json::json!({ "p_token_hash": hash }))
            .send()
            .await
            .ok()?;
        if response.status() != reqwest::StatusCode::OK {
            return None;
        }

        let mut response = response;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if body.len().checked_add(chunk.len())? > MAX_SNAPSHOT_BYTES {
                return None;
            }
            body.extend_from_slice(&chunk);
        }
        Some(body)
    }
}

fn rpc_endpoint(base: &str) -> Result<Url, &'static str> {
    if base.is_empty()
        || base.trim() != base
        || base
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte == b'\\' || byte == b'?' || byte == b'#')
    {
        return Err("invalid calendar RPC origin");
    }
    let (scheme, rest) = base
        .split_once("://")
        .ok_or("invalid calendar RPC origin")?;
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let path = &rest[authority_end..];
    if authority.is_empty() || authority.contains('@') || !(path.is_empty() || path == "/") {
        return Err("invalid calendar RPC origin");
    }

    let parsed = Url::parse(base).map_err(|_| "invalid calendar RPC origin")?;
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        return Err("invalid calendar RPC origin");
    }

    if scheme.eq_ignore_ascii_case("https") {
        if parsed.scheme() != "https" {
            return Err("invalid calendar RPC origin");
        }
    } else if scheme.eq_ignore_ascii_case("http") {
        if parsed.scheme() != "http" || !raw_loopback_authority(authority, parsed.host_str()) {
            return Err("invalid calendar RPC origin");
        }
    } else {
        return Err("invalid calendar RPC origin");
    }

    let mut endpoint = parsed;
    endpoint.set_path("/rest/v1/rpc/calendar_subscription_snapshot");
    Ok(endpoint)
}

fn raw_loopback_authority(authority: &str, parsed_host: Option<&str>) -> bool {
    let raw_host = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((literal, suffix)) = bracketed.split_once(']') else {
            return false;
        };
        if !suffix.is_empty()
            && (!suffix.starts_with(':') || !suffix[1..].bytes().all(|b| b.is_ascii_digit()))
        {
            return false;
        }
        literal
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
                host
            }
            Some((_, _)) => return false,
            None => authority,
        }
    };
    let Ok(ip) = raw_host.parse::<IpAddr>() else {
        return false;
    };
    if !ip.is_loopback() || matches!(ip, IpAddr::V4(_) if raw_host != ip.to_string()) {
        return false;
    }
    let parsed_literal = parsed_host
        .and_then(|host| {
            host.strip_prefix('[')
                .and_then(|value| value.strip_suffix(']'))
                .or(Some(host))
        })
        .and_then(|host| host.parse::<IpAddr>().ok());
    parsed_literal == Some(ip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn configuration_accepts_only_origins_and_safe_credentials() {
        assert!(CalendarRpc::new("https://db.example.test", "fictional-key").is_ok());
        assert!(CalendarRpc::new("https://db.example.test/", "fictional-key").is_ok());
        assert!(CalendarRpc::new("http://127.0.0.1:54321", "fictional-key").is_ok());
        assert!(CalendarRpc::new("http://[::1]:54321", "fictional-key").is_ok());
        for base in [
            "",
            "http://localhost:54321",
            "http://127.1:54321",
            "http://0x7f000001:54321",
            "http://user@127.0.0.1",
            "http://@127.0.0.1",
            "https://user:pass@db.example.test",
            "https://db.example.test/path",
            "https://db.example.test/.",
            "https://db.example.test/a/..",
            "https://db.example.test\\path",
            "https://db.example.test?query",
            "https://db.example.test#fragment",
            "file:///tmp",
        ] {
            assert!(CalendarRpc::new(base, "fictional-key").is_err(), "{base}");
        }
        for key in ["", "has\nnewline", "has\rreturn"] {
            assert!(CalendarRpc::new("https://db.example.test", key).is_err());
        }
    }

    async fn one_response(response: Vec<u8>) -> (CalendarRpc, tokio::task::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 4096];
            loop {
                let count = socket.read(&mut buffer).await.unwrap();
                if count == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..count]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request);
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            line.split_once(':')
                                .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                                .and_then(|(_, value)| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    let header_end = request
                        .windows(4)
                        .position(|window| window == b"\r\n\r\n")
                        .unwrap()
                        + 4;
                    if request.len() >= header_end + content_length {
                        break;
                    }
                }
            }
            socket.write_all(&response).await.unwrap();
            request
        });
        let rpc = CalendarRpc::new(&format!("http://{address}"), "fictional-api-key").unwrap();
        (rpc, task)
    }

    #[tokio::test]
    async fn malformed_hash_is_rejected_without_a_request() {
        let rpc = CalendarRpc::new("http://127.0.0.1:1", "fictional-api-key").unwrap();
        for hash in [
            "",
            &"a".repeat(63),
            &"a".repeat(65),
            &"A".repeat(64),
            &"g".repeat(64),
        ] {
            assert_eq!(rpc.snapshot(hash).await, None);
        }
    }

    #[tokio::test]
    async fn exact_rpc_request_and_json_snapshot() {
        let body = br#"{"label":"Fixture","items":[]}"#;
        let response = [
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: ".as_slice(),
            body.len().to_string().as_bytes(),
            b"\r\nConnection: close\r\n\r\n".as_slice(),
            body,
        ]
        .concat();
        let (rpc, task) = one_response(response).await;
        assert_eq!(rpc.snapshot(HASH).await, Some(body.to_vec()));
        let request = String::from_utf8(task.await.unwrap()).unwrap();
        let (headers, actual_body) = request.split_once("\r\n\r\n").unwrap();
        assert!(
            headers.starts_with("POST /rest/v1/rpc/calendar_subscription_snapshot HTTP/1.1\r\n")
        );
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("apikey: fictional-api-key"))
        );
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("authorization: Bearer fictional-api-key"))
        );
        assert_eq!(actual_body, format!("{{\"p_token_hash\":\"{HASH}\"}}"));
    }

    #[tokio::test]
    async fn redirect_and_non_200_fail_closed() {
        let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target_address = target.local_addr().unwrap();
        let (rpc, task) = one_response(format!(
            "HTTP/1.1 302 Found\r\nLocation: http://{target_address}/steal\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        ).into_bytes()).await;
        assert_eq!(rpc.snapshot(HASH).await, None);
        let request = task.await.unwrap();
        assert!(String::from_utf8_lossy(&request).contains("calendar_subscription_snapshot"));
        assert!(
            tokio::time::timeout(Duration::from_millis(250), target.accept())
                .await
                .is_err(),
            "client followed redirect to the target listener"
        );

        let (rpc, task) = one_response(
            b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_vec(),
        ).await;
        assert_eq!(rpc.snapshot(HASH).await, None);
        assert!(
            String::from_utf8_lossy(&task.await.unwrap())
                .contains("calendar_subscription_snapshot")
        );
    }

    #[tokio::test]
    async fn incrementally_rejects_chunked_response_over_limit() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let _ = socket.read(&mut request).await.unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
            let chunk = vec![b' '; 4 * 1024 * 1024];
            let prefix = format!("{:x}\r\n", chunk.len());
            for _ in 0..5 {
                if socket.write_all(prefix.as_bytes()).await.is_err()
                    || socket.write_all(&chunk).await.is_err()
                    || socket.write_all(b"\r\n").await.is_err()
                {
                    return;
                }
            }
            let _ = socket.write_all(b"0\r\n\r\n").await;
        });
        let rpc = CalendarRpc::new(&format!("http://{address}"), "fictional-api-key").unwrap();
        assert_eq!(rpc.snapshot(HASH).await, None);
        task.await.unwrap();
    }
}
