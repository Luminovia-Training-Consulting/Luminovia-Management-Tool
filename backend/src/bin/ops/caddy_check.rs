//! Owned Caddy container routing, security header, log redaction, and boundary check.
//! Ported from `scripts/hostinger-caddy-check.mjs` without Node.

mod http {
    //! Lightweight loopback HTTP client/server helpers for `caddy_check`.

    use std::collections::BTreeMap;
    use std::time::Duration;

    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::oneshot;
    use tokio::time::timeout;

    #[derive(Debug)]
    pub struct HttpResponse {
        pub status: u16,
        pub headers: BTreeMap<String, String>,
        pub body: String,
    }

    pub struct CaddyClient<'a> {
        pub binding: &'a str,
    }

    impl CaddyClient<'_> {
        pub async fn send(
            &self,
            path: &str,
            method: &str,
            extra: &[(&str, &str)],
            body: Option<&str>,
        ) -> Result<HttpResponse, String> {
            raw_http_request(self.binding, method, path, "portal.test", extra, body).await
        }
    }

    pub async fn start_mock_api() -> Result<(u16, oneshot::Sender<()>), String> {
        let listener = TcpListener::bind("0.0.0.0:0")
            .await
            .map_err(|e| format!("failed to bind mock API listener: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("mock API local_addr failed: {e}"))?
            .port();
        let (tx, mut rx) = oneshot::channel::<()>();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut rx => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break; };
                        tokio::spawn(handle_mock_conn(stream));
                    }
                }
            }
        });
        Ok((port, tx))
    }

    async fn handle_mock_conn(mut stream: TcpStream) {
        let mut buf = Vec::with_capacity(4096);
        let mut chunk = [0u8; 2048];
        let header_end = loop {
            match timeout(Duration::from_secs(5), stream.read(&mut chunk)).await {
                Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return,
                Ok(Ok(n)) => {
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos;
                    }
                    if buf.len() > 64 * 1024 {
                        return;
                    }
                }
            }
        };

        let (method, path, content_len) = {
            let head = String::from_utf8_lossy(&buf[..header_end]);
            let mut lines = head.split("\r\n");
            let req_line = lines.next().unwrap_or("");
            let mut parts = req_line.split_whitespace();
            let method = parts.next().unwrap_or("").to_owned();
            let path = parts.next().unwrap_or("").to_owned();
            let mut content_len = 0usize;
            for line in lines {
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
            (method, path, content_len)
        };

        if path.starts_with("/functions/v1/calendar-feed?") || path.starts_with("/auth/v1/recover?")
        {
            drop(stream);
            return;
        }

        let body_start = header_end + 4;
        while buf.len() - body_start < content_len {
            match timeout(Duration::from_secs(5), stream.read(&mut chunk)).await {
                Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
                Ok(Ok(n)) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        let body_end = (body_start + content_len).min(buf.len());
        let body = String::from_utf8_lossy(&buf[body_start..body_end]).into_owned();
        let payload = json!({ "method": method, "path": path, "body": body }).to_string();
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nCache-Control: public, max-age=3600\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
            payload.len(),
            payload
        );
        let _ = stream.write_all(resp.as_bytes()).await;
    }

    fn decode_chunked(raw: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let mut pos = 0;
        loop {
            let Some(rel) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
                return Err("truncated chunked response".to_owned());
            };
            let size_line = std::str::from_utf8(&raw[pos..pos + rel])
                .map_err(|_| "invalid chunk size".to_owned())?
                .split(';')
                .next()
                .unwrap_or("")
                .trim();
            let size =
                usize::from_str_radix(size_line, 16).map_err(|_| "invalid chunk hex".to_owned())?;
            pos += rel + 2;
            if size == 0 {
                break;
            }
            if pos + size + 2 > raw.len() {
                return Err("incomplete chunk payload".to_owned());
            }
            out.extend_from_slice(&raw[pos..pos + size]);
            pos += size + 2;
        }
        Ok(out)
    }

    pub async fn raw_http_request(
        addr: &str,
        method: &str,
        raw_path: &str,
        host: &str,
        extra_headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<HttpResponse, String> {
        let mut stream = timeout(Duration::from_secs(5), TcpStream::connect(addr))
            .await
            .map_err(|_| format!("connect to {addr} timed out"))?
            .map_err(|e| format!("connect to {addr} failed: {e}"))?;
        let body_bytes = body.unwrap_or("").as_bytes();
        let mut req = format!(
            "{method} {raw_path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept-Encoding: identity\r\n"
        );
        for (k, v) in extra_headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if body.is_some() || method == "POST" {
            req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
        }
        req.push_str("\r\n");
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        if !body_bytes.is_empty() {
            stream
                .write_all(body_bytes)
                .await
                .map_err(|e| e.to_string())?;
        }

        let mut raw = Vec::new();
        timeout(Duration::from_secs(5), stream.read_to_end(&mut raw))
            .await
            .map_err(|_| format!("read from {addr} timed out"))?
            .map_err(|e| e.to_string())?;
        let sep = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(|| "malformed HTTP response".to_owned())?;
        let head = String::from_utf8_lossy(&raw[..sep]);
        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("invalid HTTP status line: {status_line}"))?;
        let mut headers = BTreeMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
            }
        }
        let body_slice = &raw[sep + 4..];
        let decoded = if headers
            .get("transfer-encoding")
            .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
        {
            decode_chunked(body_slice)?
        } else {
            body_slice.to_vec()
        };
        Ok(HttpResponse {
            status,
            headers,
            body: String::from_utf8_lossy(&decoded).into_owned(),
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::Value;

        #[tokio::test(flavor = "current_thread")]
        async fn mock_api_echoes_json_and_drops_sensitive_paths() {
            let (port, tx) = start_mock_api().await.unwrap();
            let addr = format!("127.0.0.1:{port}");
            let resp = raw_http_request(
                &addr,
                "POST",
                "/rest/v1/rpc/check?a=1",
                "localhost",
                &[],
                Some("hello"),
            )
            .await
            .unwrap();
            assert_eq!(resp.status, 200);
            let json: Value = serde_json::from_str(&resp.body).unwrap();
            assert_eq!(
                json,
                json!({ "method": "POST", "path": "/rest/v1/rpc/check?a=1", "body": "hello" })
            );
            assert!(
                raw_http_request(
                    &addr,
                    "GET",
                    "/functions/v1/calendar-feed?token=secret",
                    "localhost",
                    &[],
                    None
                )
                .await
                .is_err()
            );
            let _ = tx.send(());
        }
    }
}
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use http::{CaddyClient, raw_http_request, start_mock_api};
use luminovia_backend::hex::random_hex;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::process::Command;
use tokio::time::{sleep, timeout};

use super::local_ops::{assert_local_docker, clean_environment};

const CADDY_IMAGE: &str =
    "caddy:2-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0";
const LABEL: &str = "org.luminovia.caddy-check";

fn repo_root() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir()
        && cwd.join("deploy/hostinger/Caddyfile").is_file()
    {
        return cwd;
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(parent) = manifest_dir.parent()
        && parent.join("deploy/hostinger/Caddyfile").is_file()
    {
        return parent.to_path_buf();
    }
    std::env::current_dir().unwrap_or(manifest_dir)
}

async fn docker(docker_host: &str, args: &[&str]) -> Result<String, String> {
    let mut env = clean_environment();
    env.retain(|(k, _)| k != "DOCKER_CONTEXT" && k != "DOCKER_HOST");
    env.push(("DOCKER_HOST".to_owned(), docker_host.to_owned()));
    let mut cmd = Command::new("docker");
    cmd.args(args)
        .env_clear()
        .envs(env)
        .stdin(std::process::Stdio::null());
    let output = timeout(Duration::from_secs(180), cmd.output())
        .await
        .map_err(|_| format!("docker {} timed out", args.join(" ")))?
        .map_err(|e| format!("failed to spawn docker: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if !output.status.success() {
        return Err(if stderr.is_empty() { stdout } else { stderr });
    }
    Ok(stdout)
}

async fn docker_logs_combined(docker_host: &str, container: &str) -> Result<String, String> {
    let mut env = clean_environment();
    env.retain(|(k, _)| k != "DOCKER_CONTEXT" && k != "DOCKER_HOST");
    env.push(("DOCKER_HOST".to_owned(), docker_host.to_owned()));
    let output = timeout(
        Duration::from_secs(10),
        Command::new("docker")
            .args(["logs", container])
            .env_clear()
            .envs(env)
            .output(),
    )
    .await
    .map_err(|_| "docker logs timed out".to_owned())?
    .map_err(|e| format!("docker logs failed: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

fn write_fixture_file(dir: &Path, rel: &str, content: &str) -> Result<(), String> {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, content).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn create_symlink(target: &str, link: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    {
        let _ = (target, link);
        Err("Caddy symlink check requires a Unix host with Docker.".to_owned())
    }
}

fn route_hosts(route: &Value) -> Vec<&str> {
    route
        .get("match")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("host").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

async fn adapt_caddyfile(
    docker_host: &str,
    mount: &str,
    profile: Option<&str>,
) -> Result<Vec<Value>, String> {
    let mut args = vec![
        "run".to_owned(),
        "--rm".to_owned(),
        "--network".to_owned(),
        "none".to_owned(),
        "-e".to_owned(),
        "PORTAL_DOMAIN=training.example.invalid".to_owned(),
    ];
    if let Some(p) = profile {
        args.push("-e".to_owned());
        args.push(format!("PORTAL_CADDY_ALIAS_PROFILE={p}"));
    }
    args.extend([
        "--mount".to_owned(),
        mount.to_owned(),
        CADDY_IMAGE.to_owned(),
        "caddy".to_owned(),
        "adapt".to_owned(),
        "--config".to_owned(),
        "/etc/caddy/Caddyfile".to_owned(),
        "--adapter".to_owned(),
        "caddyfile".to_owned(),
    ]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let raw = docker(docker_host, &refs).await?;
    let parsed: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let servers = parsed["apps"]["http"]["servers"]
        .as_object()
        .ok_or_else(|| "missing servers in adapted Caddy config".to_owned())?
        .values()
        .cloned()
        .collect::<Vec<_>>();
    Ok(servers)
}

async fn check_caddy_adapt(docker_host: &str, reviewed_caddyfile: &Path) -> Result<(), String> {
    let mount = format!(
        "type=bind,src={},dst=/etc/caddy/Caddyfile,readonly",
        reviewed_caddyfile.display()
    );
    for profile in [None, Some("academy_no_aliases")] {
        let academy = adapt_caddyfile(docker_host, &mount, profile).await?;
        let hosts: Vec<&str> = academy
            .iter()
            .filter_map(|s| s["routes"].as_array())
            .flatten()
            .flat_map(route_hosts)
            .collect();
        if hosts != ["training.example.invalid"] {
            return Err(format!("Unexpected Academy Caddy hosts: {hosts:?}"));
        }
    }
    let cms = adapt_caddyfile(docker_host, &mount, Some("cms_legacy_aliases")).await?;
    let mut aliases = ["lms.luminovia.org", "portal.luminovia.org"];
    aliases.sort();
    for port in [":80", ":443"] {
        let redirects: Vec<&Value> = cms
            .iter()
            .filter(|s| {
                s["listen"]
                    .as_array()
                    .is_some_and(|l| l.iter().any(|v| v == port))
            })
            .filter_map(|s| s["routes"].as_array())
            .flatten()
            .filter(|r| route_hosts(r).iter().any(|h| aliases.contains(h)))
            .collect();
        let mut found: Vec<&str> = redirects.iter().flat_map(|r| route_hosts(r)).collect();
        found.sort();
        if found != aliases {
            return Err(format!("Missing CMS legacy aliases on {port}: {found:?}"));
        }
        for redirect in redirects {
            let resp = &redirect["handle"][0]["routes"][0]["handle"][0];
            if resp["status_code"].as_u64() != Some(308)
                || resp["headers"]["Location"]
                    != json!(["https://cms.luminovia.org{http.request.uri}"])
            {
                return Err("Legacy alias redirect mismatch".to_owned());
            }
        }
    }
    println!("PASS Dedicated Academy never provisions internal CMS aliases");
    Ok(())
}

async fn check_error_logs(
    docker_host: &str,
    caddy: &str,
    client: &CaddyClient<'_>,
) -> Result<(), String> {
    let m1 = "FICTIONAL_CALENDAR_ERROR_SENTINEL";
    let m2 = "FICTIONAL_RECOVERY_ERROR_SENTINEL";
    let err_paths = [
        format!("/backend/functions/v1/calendar-feed?token={m1}&arbitrary_private_key={m1}"),
        format!("/backend/auth/v1/recover?token_hash={m2}&code={m2}"),
    ];
    let referer = format!("https://portal.test/return?token={m1}");
    for path in &err_paths {
        let r = client
            .send(
                path,
                "GET",
                &[("Referer", &referer), ("X-Fictional-Credential", m2)],
                None,
            )
            .await?;
        if r.status != 502 {
            return Err(format!("Expected 502 on {path}, got {}", r.status));
        }
    }
    sleep(Duration::from_millis(100)).await;
    let err_logs = docker_logs_combined(docker_host, caddy).await?;
    if err_logs.contains(m1) || err_logs.contains(m2) {
        return Err("Error logs retained capability or recovery query values".to_owned());
    }
    let records: Vec<Value> = err_logs
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|r| {
            r["logger"]
                .as_str()
                .is_some_and(|s| s.starts_with("http.log.error"))
        })
        .collect();
    for path in &err_paths {
        let pathname = path.split('?').next().unwrap_or("");
        let rec = records
            .iter()
            .find(|r| r["request"]["uri"].as_str() == Some(pathname))
            .ok_or_else(|| format!("Missing error diagnostic record for {pathname}"))?;
        if rec["status"].as_u64() != Some(502)
            || !rec["msg"].is_string()
            || rec["request"].get("headers").is_some()
        {
            return Err(format!("Unexpected error log record for {pathname}"));
        }
    }
    Ok(())
}

async fn check_maintenance_and_promotion(
    dir: &Path,
    client: &CaddyClient<'_>,
) -> Result<(), String> {
    let marker = dir.join("site/maintenance.enabled");
    fs::write(&marker, "fictional update window").map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&marker, fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    let maint = client
        .send(
            "/backend/rest/v1/rpc/check",
            "POST",
            &[],
            Some("must-not-reach-api"),
        )
        .await?;
    if maint.status != 503
        || maint.headers.get("retry-after").map(String::as_str) != Some("60")
        || maint.headers.get("cache-control").map(String::as_str) != Some("no-store, private")
        || client.send("/", "GET", &[], None).await?.status != 200
    {
        return Err("Maintenance fence failed".to_owned());
    }
    fs::remove_file(&marker).map_err(|e| e.to_string())?;
    if client
        .send("/backend/rest/v1/probe", "GET", &[], None)
        .await?
        .status
        != 200
    {
        return Err("Backend did not recover after maintenance marker removal".to_owned());
    }
    println!(
        "PASS owner-only maintenance marker blocks backend writes while preserving the frontend"
    );

    write_fixture_file(
        dir,
        "site/releases/second/index.html",
        "<!doctype html><title>Second fictional release</title>",
    )?;
    create_symlink("releases/second", &dir.join("site/current.next"))?;
    fs::rename(dir.join("site/current.next"), dir.join("site/current"))
        .map_err(|e| e.to_string())?;
    if !client
        .send("/", "GET", &[], None)
        .await?
        .body
        .contains("Second fictional release")
    {
        return Err("Atomic release promotion failed".to_owned());
    }
    check_public_chunks(client, "second").await?;
    create_symlink("releases/first", &dir.join("site/current.previous"))?;
    fs::rename(dir.join("site/current.previous"), dir.join("site/current"))
        .map_err(|e| e.to_string())?;
    if !client
        .send("/", "GET", &[], None)
        .await?
        .body
        .contains("Fictional portal shell")
    {
        return Err("Atomic release rollback failed".to_owned());
    }
    check_public_chunks(client, "first").await?;
    println!("PASS release promotion is atomic inside the mounted parent and old assets remain");
    Ok(())
}

async fn check_public_chunks(client: &CaddyClient<'_>, release: &str) -> Result<(), String> {
    for (path, expected) in [
        ("/assets/fictional-a1b2c3.js", "shared asset"),
        ("/workbox-a1b2c3.js", "shared worker"),
        ("/assets/current-d4e5f6.js", release),
        ("/workbox-d4e5f6.js", release),
    ] {
        let response = client.send(path, "GET", &[], None).await?;
        if response.status != 200
            || response.body != expected
            || response.headers.get("cache-control").map(String::as_str)
                != Some("public, max-age=31536000, immutable")
        {
            return Err(format!("Incorrect public chunk or cache policy: {path}"));
        }
    }
    for path in [
        "/assets/missing-old-chunk.js",
        "/workbox-missing.js",
        "/assets/private/probe.js",
        "/assets/.env.local",
    ] {
        let response = client.send(path, "GET", &[], None).await?;
        if response.status != 404
            || response.body.contains("FICTIONAL_PRIVATE_FIXTURE")
            || response.body.contains("<!doctype html>")
        {
            return Err(format!("Expected chunk rejection: {path}"));
        }
    }
    Ok(())
}

async fn run_live_checks(
    docker_host: &str,
    caddy: &str,
    dir: &Path,
    binding: &str,
) -> Result<usize, String> {
    let mut passed = 1usize;
    let client = CaddyClient { binding };

    for path in [
        "/demo",
        "/demo/",
        "/demo/courses?from=bookmark",
        "/DEMO",
        "/%64emo",
    ] {
        let r = client.send(path, "GET", &[], None).await?;
        if r.status != 404 || r.headers.get("cache-control").map(String::as_str) != Some("no-store")
        {
            return Err(format!(
                "Retired demo URL failed: {path} status={}",
                r.status
            ));
        }
    }
    let help = client.send("/help", "GET", &[], None).await?;
    if help.status != 200 || !help.body.contains("Fictional portal shell") {
        return Err("Ordinary SPA route /help failed".to_owned());
    }
    passed += 1;
    println!("PASS Retired demo URLs return an uncached 404 before SPA fallback");

    let alias_binding = docker(docker_host, &["port", caddy, "80/tcp"]).await?;
    let legacy_path = "/help?topic=calendar&source=fictional%20bookmark";
    for host in ["lms.luminovia.org", "portal.luminovia.org"] {
        let r = raw_http_request(&alias_binding, "GET", legacy_path, host, &[], None).await?;
        if r.status != 308
            || r.headers.get("location").map(String::as_str)
                != Some(&format!("https://cms.luminovia.org{legacy_path}"))
        {
            return Err(format!("Legacy host redirect failed for {host}"));
        }
    }
    passed += 1;
    println!("PASS legacy HTTP hostnames preserve deep links and query strings");

    for path in [
        "auth/v1/token",
        "rest/v1/rpc/check",
        "realtime/v1/websocket",
        "storage/v1/object/test",
        "functions/v1/files",
    ] {
        let r = client
            .send(
                &format!("/backend/{path}?fictional=one"),
                "POST",
                &[],
                Some("fictional-payload"),
            )
            .await?;
        let parsed: Value = serde_json::from_str(&r.body).map_err(|e| e.to_string())?;
        if r.status != 200
            || parsed
                != json!({ "method": "POST", "path": format!("/{path}?fictional=one"), "body": "fictional-payload" })
        {
            return Err(format!("Allowed API proxy failed for {path}"));
        }
    }
    passed += 1;
    println!("PASS allowed APIs strip exactly one backend prefix and preserve method/body/query");

    if client
        .send("/backend/rest/v1/probe", "GET", &[], None)
        .await?
        .headers
        .get("cache-control")
        .map(String::as_str)
        != Some("no-store, private")
    {
        return Err("Backend response overrode no-store, private".to_owned());
    }
    passed += 1;
    println!("PASS backend replies cannot override private no-store with upstream public caching");

    for path in [
        "admin",
        "pg",
        "api/platform",
        "rest/v1evil/probe",
        "functions/v1evil/probe",
    ] {
        let r = client
            .send(&format!("/backend/{path}"), "GET", &[], None)
            .await?;
        if r.status != 404 || r.body.contains("Fictional portal shell") {
            return Err(format!("Management/evil path leaked: {path}"));
        }
    }
    passed += 1;
    println!("PASS Studio and management routes stay outside the public API allowlist");

    for (name, text) in [
        ("invite", "invitation"),
        ("recovery", "recovery"),
        ("authenticator-enrolled", "factor added"),
        ("authenticator-unenrolled", "factor removed"),
    ] {
        let r = client
            .send(&format!("/mail-templates/{name}.html"), "GET", &[], None)
            .await?;
        if r.status != 200
            || r.headers.get("cache-control").map(String::as_str) != Some("no-store")
            || !r.body.contains(&format!("Fictional {text} template"))
        {
            return Err(format!("Mail template check failed: {name}"));
        }
    }
    if client
        .send("/mail-templates/unapproved.html", "GET", &[], None)
        .await?
        .status
        != 404
    {
        return Err("Unapproved mail template was not 404".to_owned());
    }
    passed += 1;
    println!("PASS approved Auth mail templates are public and never cached");

    let spa = client.send("/jobs/fictional-id", "GET", &[], None).await?;
    if spa.status != 200
        || !spa.body.contains("Fictional portal shell")
        || spa.headers.get("cache-control").map(String::as_str)
            != Some("no-cache, no-store, must-revalidate")
    {
        return Err("SPA fallback failed".to_owned());
    }
    passed += 1;
    println!("PASS SPA deep links fall back to an uncached shell");

    for path in ["/sw.js", "/manifest.webmanifest"] {
        let r = client.send(path, "GET", &[], None).await?;
        if r.status != 200
            || r.headers.get("cache-control").map(String::as_str)
                != Some("no-cache, no-store, must-revalidate")
        {
            return Err(format!("Uncached metadata failed: {path}"));
        }
    }
    check_public_chunks(&client, "first").await?;
    passed += 1;
    println!(
        "PASS service worker/manifest update metadata stay uncached and hashed assets immutable"
    );

    for path in [
        "/.env.local",
        "/%2eenv.local",
        "/.git/config",
        "/supabase/config.toml",
        "/deploy/probe",
        "/private/probe",
    ] {
        let r = client.send(path, "GET", &[], None).await?;
        if r.status != 404 || r.body.contains("FICTIONAL_PRIVATE_FIXTURE") {
            return Err(format!("Private path exposed: {path}"));
        }
    }
    passed += 1;
    println!("PASS private/config paths remain denied even when real files exist");

    let log_sentinel = "FICTIONAL_AUTH_LOG_SENTINEL";
    let auth_cb = client
        .send(
            &format!("/auth/callback?token_hash={log_sentinel}"),
            "GET",
            &[],
            None,
        )
        .await?;
    if auth_cb.headers.get("referrer-policy").map(String::as_str) != Some("no-referrer")
        || auth_cb.headers.get("x-frame-options").map(String::as_str) != Some("DENY")
        || auth_cb
            .headers
            .get("x-content-type-options")
            .map(String::as_str)
            != Some("nosniff")
        || !auth_cb
            .headers
            .get("content-security-policy")
            .is_some_and(|v| v.contains("connect-src 'self' wss://portal.test"))
    {
        return Err("Security headers mismatch on /auth/callback".to_owned());
    }
    sleep(Duration::from_millis(100)).await;
    if docker_logs_combined(docker_host, caddy)
        .await?
        .contains(log_sentinel)
    {
        return Err("Auth query sentinel appeared in Caddy logs".to_owned());
    }
    let adapted_raw = docker(
        docker_host,
        &[
            "exec",
            caddy,
            "caddy",
            "adapt",
            "--config",
            "/etc/caddy/Caddyfile",
            "--adapter",
            "caddyfile",
        ],
    )
    .await?;
    let adapted: Value = serde_json::from_str(&adapted_raw).map_err(|e| e.to_string())?;
    if !adapted["apps"]["http"]["servers"]
        .as_object()
        .is_some_and(|m| m.values().all(|s| s.get("logs").is_none()))
    {
        return Err("Caddy HTTP server access logs must be disabled".to_owned());
    }
    passed += 1;
    println!(
        "PASS auth query strings are absent from Caddy access logs and security headers present"
    );

    check_error_logs(docker_host, caddy, &client).await?;
    passed += 1;
    println!(
        "PASS upstream transport errors retain diagnostics but strip calendar and recovery query credentials"
    );

    check_maintenance_and_promotion(dir, &client).await?;
    passed += 2;
    Ok(passed)
}

pub async fn run_caddy_check(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("Usage: luminovia-ops --caddy-check");
        return ExitCode::FAILURE;
    }
    match run_impl().await {
        Ok(passed) => {
            println!("{passed} Caddy HTTP checks passed; owned containers/network removed.");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Caddy check failed: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run_impl() -> Result<usize, String> {
    let docker_host = assert_local_docker(false)?;
    let id = random_hex(8).map_err(|e| format!("random hex failed: {e}"))?;
    let network = format!("portal-caddy-check-{id}");
    let caddy = format!("{network}-web");
    let temp = TempDir::new().map_err(|e| format!("tempdir failed: {e}"))?;
    let dir = temp.path();

    let source = fs::read_to_string(repo_root().join("deploy/hostinger/Caddyfile"))
        .map_err(|e| format!("failed to read Caddyfile: {e}"))?;
    if source.split("{$PORTAL_DOMAIN} {").count() != 2 || source.split("\tadmin off").count() != 2 {
        return Err("Unexpected Caddyfile structure".to_owned());
    }
    let test_caddyfile = source
        .replace("\tadmin off", "\tadmin off\n\tauto_https off")
        .replace("{$PORTAL_DOMAIN} {", "http://:8080 {");
    write_fixture_file(dir, "Caddyfile", &test_caddyfile)?;
    write_fixture_file(dir, "Reviewed.Caddyfile", &source)?;
    check_caddy_adapt(&docker_host, &dir.join("Reviewed.Caddyfile")).await?;

    write_fixture_file(
        dir,
        "site/releases/first/index.html",
        "<!doctype html><title>Fictional portal shell</title>",
    )?;
    write_fixture_file(dir, "site/assets/fictional-a1b2c3.js", "shared asset")?;
    write_fixture_file(dir, "site/workbox-a1b2c3.js", "shared worker")?;
    for release in ["first", "second"] {
        for path in ["assets/current-d4e5f6.js", "workbox-d4e5f6.js"] {
            write_fixture_file(dir, &format!("site/releases/{release}/{path}"), release)?;
        }
        for path in ["assets/private/probe.js", "assets/.env.local"] {
            write_fixture_file(
                dir,
                &format!("site/releases/{release}/{path}"),
                "FICTIONAL_PRIVATE_FIXTURE",
            )?;
        }
    }
    // The second release also contains the old names. Shared copies must win.
    for path in ["assets/fictional-a1b2c3.js", "workbox-a1b2c3.js"] {
        write_fixture_file(dir, &format!("site/releases/second/{path}"), "shadow")?;
    }
    write_fixture_file(
        dir,
        "site/releases/first/sw.js",
        "// fictional service worker",
    )?;
    write_fixture_file(
        dir,
        "site/releases/first/manifest.webmanifest",
        r#"{"name":"Fictional portal"}"#,
    )?;
    create_symlink("releases/first", &dir.join("site/current"))?;
    for name in [
        ".env.local",
        ".git/config",
        "supabase/config.toml",
        "deploy/probe",
        "private/probe",
    ] {
        write_fixture_file(
            dir,
            &format!("site/releases/first/{name}"),
            "FICTIONAL_PRIVATE_FIXTURE_MUST_NEVER_BE_SERVED",
        )?;
    }
    write_fixture_file(
        dir,
        "templates/invite.html",
        "<p>Fictional invitation template</p>",
    )?;
    write_fixture_file(
        dir,
        "templates/recovery.html",
        "<p>Fictional recovery template</p>",
    )?;
    write_fixture_file(
        dir,
        "templates/authenticator-enrolled.html",
        "<p>Fictional factor added template</p>",
    )?;
    write_fixture_file(
        dir,
        "templates/authenticator-unenrolled.html",
        "<p>Fictional factor removed template</p>",
    )?;
    write_fixture_file(
        dir,
        "templates/unapproved.html",
        "UNAPPROVED_TEMPLATE_MUST_NEVER_BE_SERVED",
    )?;

    let (api_port, shutdown_tx) = start_mock_api().await?;
    let label_kv = format!("{LABEL}={id}");
    let upstream_env = format!("PORTAL_API_UPSTREAM=host.docker.internal:{api_port}");
    let caddy_mount = format!(
        "type=bind,src={},dst=/etc/caddy/Caddyfile,readonly",
        dir.join("Caddyfile").display()
    );
    let site_mount = format!(
        "type=bind,src={},dst=/srv,readonly",
        dir.join("site").display()
    );
    let tpl_mount = format!(
        "type=bind,src={},dst=/mail-templates,readonly",
        dir.join("templates").display()
    );

    let res = async {
        docker(
            &docker_host,
            &["network", "create", "--label", &label_kv, &network],
        )
        .await?;
        docker(
            &docker_host,
            &[
                "run",
                "-d",
                "--name",
                &caddy,
                "--label",
                &label_kv,
                "--network",
                &network,
                "--add-host=host.docker.internal:host-gateway",
                "-p",
                "127.0.0.1::8080",
                "-p",
                "127.0.0.1::80",
                "-e",
                "PORTAL_DOMAIN=portal.test",
                "-e",
                "PORTAL_CADDY_ALIAS_PROFILE=cms_legacy_aliases",
                "-e",
                &upstream_env,
                "-e",
                "NO_PROXY=api,host.docker.internal",
                "-e",
                "no_proxy=api,host.docker.internal",
                "--mount",
                &caddy_mount,
                "--mount",
                &site_mount,
                "--mount",
                &tpl_mount,
                CADDY_IMAGE,
            ],
        )
        .await?;
        let binding = docker(&docker_host, &["port", &caddy, "8080/tcp"]).await?;
        let mut ready = 0u16;
        for n in 0..60 {
            if let Ok(r) = raw_http_request(
                &binding,
                "GET",
                "/backend/rest/v1/readiness",
                "portal.test",
                &[],
                None,
            )
            .await
            {
                ready = r.status;
                if ready == 200 || (ready == 404 && n > 2) {
                    break;
                }
            }
            sleep(Duration::from_millis(100)).await;
        }
        if ready != 200 {
            return Err("Caddy must proxy the allowed backend before its 404 fallback".to_owned());
        }
        run_live_checks(&docker_host, &caddy, dir, &binding).await
    }
    .await;

    let _ = shutdown_tx.send(());
    if let Ok(owner) = docker(
        &docker_host,
        &[
            "inspect",
            "--format",
            &format!("{{{{index .Config.Labels \"{LABEL}\"}}}}"),
            &caddy,
        ],
    )
    .await
        && owner == id
    {
        let _ = docker(&docker_host, &["rm", "-f", &caddy]).await;
    }
    if let Ok(owner) = docker(
        &docker_host,
        &[
            "network",
            "inspect",
            "--format",
            &format!("{{{{index .Labels \"{LABEL}\"}}}}"),
            &network,
        ],
    )
    .await
        && owner == id
    {
        let _ = docker(&docker_host, &["network", "rm", &network]).await;
    }
    res
}
