//! Shared local runtime environment, redaction, HTTP readiness, dependency,
//! and local Docker Engine verification helpers.
//!
//! Ported from `scripts/runtime-lib.mjs` and `scripts/runtime-safety.test.mjs`.

use super::super::local_ops;
pub(crate) use super::super::local_ops::supabase_bin;
use super::command::{CancelSignal, CommandOptions, run_command};
use super::{RUNTIME_VERSION, RuntimeError, RuntimeErrorKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
#[cfg(unix)]
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Resolves the `nuxt` CLI executable inside `checkout/frontend/node_modules/.bin`.
pub fn nuxt_bin(checkout: &Path) -> PathBuf {
    #[cfg(windows)]
    let candidate = checkout.join("frontend/node_modules/.bin/nuxt.cmd");
    #[cfg(not(windows))]
    let candidate = checkout.join("frontend/node_modules/.bin/nuxt");
    if candidate.exists() {
        candidate
    } else {
        checkout.join("frontend/node_modules/.bin/nuxt")
    }
}

/// Removes inherited service/cloud credentials before subprocesses and merges explicit `extra` overrides.
pub fn clean_environment(extra: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut map: BTreeMap<String, String> = local_ops::clean_environment().into_iter().collect();
    for &(k, v) in extra {
        map.insert(k.to_owned(), v.to_owned());
    }
    map.into_iter().collect()
}

/// Writes `.local/runtime.json` with private directory and file permissions.
pub fn write_state(checkout: &Path, state: &local_ops::RuntimeState) -> Result<(), RuntimeError> {
    local_ops::private_directory(&checkout.join(".local"))
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Io, e))?;
    let serialized = serde_json::to_string_pretty(state)
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Io, e.to_string()))?;
    local_ops::private_write(
        &checkout.join(".local/runtime.json"),
        &format!("{serialized}\n"),
    )
    .map_err(|e| RuntimeError::new(RuntimeErrorKind::Io, e))
}

/// Allow the built PWA to sign in only on the canonical disposable test project.
pub fn local_edge_origins(id: &str, site: &str) -> Vec<String> {
    let mut origins = vec![site.to_owned(), site.replace("127.0.0.1", "localhost")];
    if id
        .strip_prefix("luminovia-portal-test-")
        .is_some_and(|hex| luminovia_backend::hex::is_lower_hex(hex, 8))
        && site == "http://127.0.0.1:5273"
    {
        origins.push("http://127.0.0.1:4273".to_owned());
    }
    origins
}

/// Waits within `timeout` for `expected_status` from a credential-free loopback HTTP endpoint.
pub async fn wait_for_http(
    url: &str,
    timeout: Duration,
    expected_status: u16,
    cancel: Option<&CancelSignal>,
) -> Result<(), RuntimeError> {
    let target = local_ops::local_url(url, "Readiness URL")
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::InvalidInput, e))?;
    let origin = format!(
        "{}://{}:{}",
        target.scheme(),
        target.host_str().unwrap_or("127.0.0.1"),
        target.port_or_known_default().unwrap_or(80)
    );
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Http, e.to_string()))?;

    let deadline = Instant::now() + timeout;
    loop {
        if cancel.is_some_and(CancelSignal::is_cancelled) {
            return Err(RuntimeError::cancelled("Readiness check cancelled."));
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline.saturating_duration_since(now);
        let req_timeout = remaining
            .min(Duration::from_secs(2))
            .max(Duration::from_millis(1));
        let send_fut = client.get(target.clone()).timeout(req_timeout).send();
        let resp_res = match cancel {
            Some(sig) => tokio::select! {
                r = send_fut => Some(r),
                _ = sig.cancelled() => return Err(RuntimeError::cancelled("Readiness check cancelled.")),
            },
            None => Some(send_fut.await),
        };
        if let Some(Ok(resp)) = resp_res {
            let status = resp.status().as_u16();
            drop(resp);
            if status == expected_status && Instant::now() < deadline {
                return Ok(());
            }
        }
        let pause = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(500));
        if pause.is_zero() {
            break;
        }
        match cancel {
            Some(sig) => tokio::select! {
                _ = tokio::time::sleep(pause) => {}
                _ = sig.cancelled() => return Err(RuntimeError::cancelled("Readiness check cancelled.")),
            },
            None => tokio::time::sleep(pause).await,
        }
    }

    Err(RuntimeError::new(
        RuntimeErrorKind::Timeout,
        format!("Local service did not become ready at {origin}."),
    ))
}

fn dir_dependencies_are_valid(dir: &Path) -> bool {
    let Ok(pkg_raw) = fs::read_to_string(dir.join("package.json")) else {
        return false;
    };
    let Ok(lock_raw) = fs::read_to_string(dir.join("package-lock.json")) else {
        return false;
    };
    let Ok(installed_raw) = fs::read_to_string(dir.join("node_modules/.package-lock.json")) else {
        return false;
    };
    let (Ok(pkg), Ok(lock), Ok(installed)) = (
        serde_json::from_str::<Value>(&pkg_raw),
        serde_json::from_str::<Value>(&lock_raw),
        serde_json::from_str::<Value>(&installed_raw),
    ) else {
        return false;
    };
    for section in ["dependencies", "devDependencies"] {
        if let Some(map) = pkg.get(section).and_then(Value::as_object) {
            for (name, ver) in map {
                let key = format!("node_modules/{name}");
                let lock_v = lock
                    .pointer(&format!("/packages/{key}/version"))
                    .or_else(|| {
                        lock.get("packages")
                            .and_then(|p| p.get(&key))
                            .and_then(|m| m.get("version"))
                    });
                let inst_v = installed
                    .get("packages")
                    .and_then(|p| p.get(&key))
                    .and_then(|m| m.get("version"));
                if lock_v != Some(ver)
                    || inst_v != Some(ver)
                    || !dir
                        .join("node_modules")
                        .join(name)
                        .join("package.json")
                        .exists()
                {
                    return false;
                }
            }
        }
    }
    true
}

/// Returns `true` when `node_modules/.package-lock.json` matches `package.json` and `package-lock.json`
/// in the root checkout and (when present) in `frontend/`.
#[cfg(test)]
pub fn dependencies_are_valid(checkout: &Path) -> bool {
    let frontend = checkout.join("frontend");
    dir_dependencies_are_valid(checkout)
        && (!frontend.join("package.json").is_file() || dir_dependencies_are_valid(&frontend))
}

/// Checks installed root and frontend dependencies against their lockfiles and runs `npm ci` when needed.
pub async fn ensure_dependencies(checkout: &Path) -> Result<(), RuntimeError> {
    #[cfg(windows)]
    let npm = Path::new("npm.cmd");
    #[cfg(not(windows))]
    let npm = Path::new("npm");
    if !dir_dependencies_are_valid(checkout) {
        println!("Installing locked dependencies …");
        let opts = CommandOptions::new(checkout, clean_environment(&[]));
        run_command(npm, &["ci"], opts).await?;
    }
    let frontend = checkout.join("frontend");
    if frontend.join("package.json").is_file() && !dir_dependencies_are_valid(&frontend) {
        println!("Installing locked frontend dependencies …");
        let opts = CommandOptions::new(&frontend, clean_environment(&[]));
        run_command(npm, &["ci"], opts).await?;
    }
    Ok(())
}

/// Async local Docker Engine validation (including timeout retry and Unix `docker.service` startup).
pub async fn assert_local_docker(
    checkout: &Path,
    start_service: bool,
) -> Result<String, RuntimeError> {
    let docker_context = std::env::var("DOCKER_CONTEXT")
        .ok()
        .filter(|s| !s.is_empty());
    let docker_host_env = std::env::var("DOCKER_HOST").ok().filter(|s| !s.is_empty());

    let host = if docker_context.is_none()
        && let Some(h) = docker_host_env
    {
        h
    } else {
        let mut args = vec!["context", "inspect"];
        if let Some(ref ctx) = docker_context {
            args.push(ctx);
        }
        args.extend(["--format", "{{.Endpoints.docker.Host}}"]);
        let mut opts = CommandOptions::new(checkout, clean_environment(&[]));
        opts.quiet = true;
        opts.timeout = Duration::from_secs(10);
        run_command(Path::new("docker"), &args, opts)
            .await?
            .trim()
            .to_owned()
    };

    if !host.starts_with("unix://") && !host.starts_with("npipe://") {
        let url = reqwest::Url::parse(&host).map_err(|_| {
            RuntimeError::new(
                RuntimeErrorKind::Docker,
                "Docker context is not a supported local endpoint.",
            )
        })?;
        let proto_ok = matches!(url.scheme(), "tcp" | "http" | "https");
        let host_ok = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if !proto_ok || !host_ok {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Docker,
                "This local launcher refuses a remote Docker context. Select a local Docker Engine first.",
            ));
        }
    }

    let probe = |timeout: Duration| {
        let host = host.clone();
        let checkout = checkout.to_path_buf();
        async move {
            let mut env = clean_environment(&[("DOCKER_HOST", &host)]);
            env.retain(|(k, _)| k != "DOCKER_CONTEXT");
            let mut opts = CommandOptions::new(checkout, env);
            opts.quiet = true;
            opts.timeout = timeout;
            run_command(
                Path::new("docker"),
                &["info", "--format", "{{.ServerVersion}}"],
                opts,
            )
            .await
        }
    };

    let probe_with_retry = || async {
        match probe(Duration::from_secs(10)).await {
            Ok(out) => Ok(out),
            Err(err) if err.kind == RuntimeErrorKind::Timeout => {
                probe(Duration::from_secs(25)).await
            }
            Err(err) => Err(err),
        }
    };

    if let Err(err) = probe_with_retry().await {
        if !start_service || err.message.starts_with("Could not start program") {
            return Err(err);
        }
        let lower = err.message.to_ascii_lowercase();
        if lower.contains("permission denied") {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Docker,
                "Docker socket access was denied. Run docker info as your regular user and fix Docker access before retrying ./portal start.",
            ));
        }
        #[cfg(unix)]
        {
            let default_socket = matches!(
                host.as_str(),
                "unix:///var/run/docker.sock" | "unix:///run/docker.sock"
            );
            if !default_socket
                || (!lower.contains("cannot connect")
                    && !lower.contains("connection refused")
                    && !lower.contains("no such file"))
            {
                return Err(RuntimeError::new(
                    RuntimeErrorKind::Docker,
                    "The selected local Docker Engine is unavailable. Start it or check your Docker context with docker context ls and docker info.",
                ));
            }
            println!("Docker is stopped or unavailable. Starting the local docker.service …");
            let interactive = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
            if interactive {
                let _ = tokio::process::Command::new("systemctl")
                    .args(["start", "docker.service"])
                    .stdin(Stdio::inherit())
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::inherit())
                    .status()
                    .await;
            } else {
                let mut opts = CommandOptions::new(checkout, clean_environment(&[]));
                opts.quiet = true;
                opts.timeout = Duration::from_secs(60);
                let _ = run_command(
                    Path::new("systemctl"),
                    &["--no-ask-password", "start", "docker.service"],
                    opts,
                )
                .await;
            }

            if let Err(retry_err) = probe_with_retry().await {
                let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                let missing_modules = !kernel.is_empty()
                    && Path::new("/usr/lib/modules").exists()
                    && !Path::new("/usr/lib/modules").join(&kernel).exists();
                let guidance = if retry_err
                    .message
                    .to_ascii_lowercase()
                    .contains("permission denied")
                {
                    "Docker is unreachable with your current socket permissions. Check docker info as your regular user.".to_owned()
                } else if missing_modules {
                    format!(
                        "The module directory for the running kernel ({kernel}) is missing. If Linux was updated, reboot into the installed kernel, then retry ./portal start."
                    )
                } else {
                    "Run sudo systemctl start docker.service in a terminal. If it fails, inspect journalctl -b -u docker.service -n 30 --no-pager.".to_owned()
                };
                return Err(RuntimeError::new(
                    RuntimeErrorKind::Docker,
                    format!("The local Docker Engine is unavailable. {guidance}"),
                ));
            }
        }
        #[cfg(not(unix))]
        {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Docker,
                format!(
                    "The selected local Docker Engine is unavailable: {}",
                    err.message
                ),
            ));
        }
    }

    let _ = RUNTIME_VERSION;
    Ok(host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    #[test]
    fn edge_origins_and_dependency_validation_work() {
        assert_eq!(
            local_edge_origins("luminovia-portal-test-1234abcd", "http://127.0.0.1:5273"),
            vec![
                "http://127.0.0.1:5273",
                "http://localhost:5273",
                "http://127.0.0.1:4273",
            ]
        );
        assert_eq!(
            local_edge_origins("luminovia-portal", "http://127.0.0.1:5173"),
            vec!["http://127.0.0.1:5173", "http://localhost:5173"]
        );

        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("node_modules")).unwrap();
        let lock = r#"{"lockfileVersion":3,"packages":{}}"#;
        fs::write(dir.path().join("package.json"), "{}").unwrap();
        fs::write(dir.path().join("package-lock.json"), lock).unwrap();
        fs::write(dir.path().join("node_modules/.package-lock.json"), lock).unwrap();
        assert!(dependencies_are_valid(dir.path()));
        assert!(!dir.path().join(".local").exists());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn wait_for_http_rejects_redirects_remote_urls_and_slow_servers() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let n = tokio::io::AsyncReadExt::read(&mut sock, &mut buf)
                        .await
                        .unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.starts_with("GET /redirect ") {
                        let _ = sock
                            .write_all(b"HTTP/1.1 302 Found\r\nLocation: /healthy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                    } else if req.starts_with("GET /healthy ") {
                        let _ = sock
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                    } else {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                });
            }
        });

        let origin = format!("http://127.0.0.1:{}", addr.port());
        let remote_err = wait_for_http(
            "https://remote.example.invalid/check",
            Duration::from_millis(0),
            200,
            None,
        )
        .await
        .unwrap_err();
        assert!(
            remote_err
                .message
                .contains("credential-free loopback HTTP URL")
        );

        let redir_err = wait_for_http(
            &format!("{origin}/redirect"),
            Duration::from_millis(120),
            200,
            None,
        )
        .await
        .unwrap_err();
        assert!(redir_err.message.contains("did not become ready"));

        wait_for_http(
            &format!("{origin}/healthy"),
            Duration::from_secs(2),
            200,
            None,
        )
        .await
        .unwrap();

        let started = Instant::now();
        let slow_err = wait_for_http(
            &format!("{origin}/slow"),
            Duration::from_millis(100),
            200,
            None,
        )
        .await
        .unwrap_err();
        assert!(slow_err.message.contains("did not become ready"));
        assert!(started.elapsed() < Duration::from_secs(1));
        server.abort();
    }
}
