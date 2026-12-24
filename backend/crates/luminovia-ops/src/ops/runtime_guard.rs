//! Host runtime guards: bounded worker dispatch retries and cgroup memory pressure monitoring.
//!
//! Ported from:
//! - `deploy/hostinger/selfhost/runtime/worker-dispatch.mjs`
//! - `deploy/hostinger/selfhost/runtime/memory-pressure.ts`

use serde::{Deserialize, Serialize};
use std::future::Future;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

pub const CHECK_INTERVAL_MS: u64 = 1_000;
pub const PRESSURE_THRESHOLD: f64 = 0.8;
pub const CLEANUP_TIMEOUT_MS: u64 = 1_000;
pub const RETRY_INTERVAL_MS: u64 = 5_000;

/// Options controlling worker request dispatch and bounded retries.
pub struct DispatchOptions<FCreate, FPrepare, FIsRetired, FOnRetry> {
    pub create_worker: FCreate,
    pub prepare_request: FPrepare,
    pub is_retired: FIsRetired,
    pub on_retry: FOnRetry,
    pub max_retries: usize,
}

/// Trait implemented by an isolated worker handle that can execute a prepared request.
pub trait WorkerHandle<Req, Res, Err> {
    fn dispatch_request(&mut self, request: Req) -> impl Future<Output = Result<Res, Err>>;
}

/// Metadata-carrying request wrapper so retry eligibility can check for live body streams.
pub trait DispatchRequest {
    fn is_bodyless(&self) -> bool;
}

/// Dispatches a request to a worker, retrying at most `max_retries` times only when
/// the request is bodyless and the worker failed because it was retired.
///
/// Forwarding a live stream only happens once because cloning a streaming body
/// creates an unread tee branch that buffers the entire upload in the main isolate.
pub async fn dispatch_to_worker<
    Req,
    Res,
    Err,
    W,
    FCreate,
    FutCreate,
    FPrepare,
    FIsRetired,
    FOnRetry,
>(
    request: Req,
    mut options: DispatchOptions<FCreate, FPrepare, FIsRetired, FOnRetry>,
) -> Result<Res, Err>
where
    Req: DispatchRequest,
    W: WorkerHandle<Req, Res, Err>,
    FCreate: FnMut() -> FutCreate,
    FutCreate: Future<Output = Result<W, Err>>,
    FPrepare: FnMut(&Req) -> Req,
    FIsRetired: FnMut(&Err) -> bool,
    FOnRetry: FnMut(usize),
{
    let mut retries_left = options.max_retries;
    let bodyless = request.is_bodyless();

    loop {
        let mut can_retry = true;
        let attempt = async {
            let mut worker = (options.create_worker)().await?;
            can_retry = bodyless;
            let prepared = (options.prepare_request)(&request);
            worker.dispatch_request(prepared).await
        }
        .await;

        match attempt {
            Ok(response) => return Ok(response),
            Err(err) => {
                if !can_retry || retries_left == 0 || !(options.is_retired)(&err) {
                    return Err(err);
                }
                (options.on_retry)(retries_left);
                retries_left -= 1;
            }
        }
    }
}

/// Simple HTTP request description used by the `--worker-dispatch` CLI subcommand.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct HttpWorkerRequest {
    pub url: String,
    #[serde(default = "default_method")]
    pub method: String,
    #[serde(default)]
    pub has_body: bool,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
}

fn default_method() -> String {
    "GET".to_owned()
}

impl DispatchRequest for HttpWorkerRequest {
    fn is_bodyless(&self) -> bool {
        !self.has_body && self.body.is_none()
    }
}

struct HttpWorker {
    client: reqwest::Client,
}

#[derive(Debug)]
struct HttpWorkerError {
    message: String,
    retired: bool,
}

impl WorkerHandle<HttpWorkerRequest, (u16, String), HttpWorkerError> for HttpWorker {
    async fn dispatch_request(
        &mut self,
        request: HttpWorkerRequest,
    ) -> Result<(u16, String), HttpWorkerError> {
        let method = reqwest::Method::from_bytes(request.method.as_bytes()).map_err(|_| {
            HttpWorkerError {
                message: format!("invalid HTTP method: {}", request.method),
                retired: false,
            }
        })?;
        let mut builder = self.client.request(method, &request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        let response = builder.send().await.map_err(|err| HttpWorkerError {
            message: err.to_string(),
            retired: err.is_connect() || err.is_request(),
        })?;
        let status = response.status().as_u16();
        let text = response.text().await.map_err(|err| HttpWorkerError {
            message: err.to_string(),
            retired: false,
        })?;
        if status == 503 && text.contains("WORKER_RETIRED") {
            return Err(HttpWorkerError {
                message: format!("worker retired (HTTP {status})"),
                retired: true,
            });
        }
        Ok((status, text))
    }
}

/// CLI entrypoint for `--worker-dispatch`.
pub async fn run_worker_dispatch(args: &[String]) -> ExitCode {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        eprintln!(
            "Usage: luminovia-ops --worker-dispatch [--url <URL>] [--method <METHOD>] [--max-retries <N>] [--has-body] [--body <TEXT>]"
        );
        return ExitCode::SUCCESS;
    }

    let mut url: Option<String> = None;
    let mut method = "GET".to_owned();
    let mut max_retries: usize = 2;
    let mut has_body = false;
    let mut body: Option<String> = None;

    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--url" => {
                idx += 1;
                let Some(val) = args.get(idx) else {
                    eprintln!("--url requires a value");
                    return ExitCode::FAILURE;
                };
                url = Some(val.clone());
            }
            "--method" => {
                idx += 1;
                let Some(val) = args.get(idx) else {
                    eprintln!("--method requires a value");
                    return ExitCode::FAILURE;
                };
                method = val.clone();
            }
            "--max-retries" => {
                idx += 1;
                let Some(val) = args.get(idx) else {
                    eprintln!("--max-retries requires a value");
                    return ExitCode::FAILURE;
                };
                let Ok(parsed) = val.parse::<usize>() else {
                    eprintln!("invalid --max-retries: {val}");
                    return ExitCode::FAILURE;
                };
                max_retries = parsed;
            }
            "--has-body" => {
                has_body = true;
            }
            "--body" => {
                idx += 1;
                let Some(val) = args.get(idx) else {
                    eprintln!("--body requires a value");
                    return ExitCode::FAILURE;
                };
                has_body = true;
                body = Some(val.clone());
            }
            other => {
                eprintln!("unknown --worker-dispatch option: {other}");
                return ExitCode::FAILURE;
            }
        }
        idx += 1;
    }

    let req = if let Some(url) = url {
        HttpWorkerRequest {
            url,
            method,
            has_body,
            body,
            headers: Vec::new(),
        }
    } else {
        let mut raw = String::new();
        if let Err(err) = io::stdin().take(1024 * 1024).read_to_string(&mut raw) {
            eprintln!("failed to read stdin: {err}");
            return ExitCode::FAILURE;
        }
        if raw.trim().is_empty() {
            eprintln!("--url or JSON request on stdin is required");
            return ExitCode::FAILURE;
        }
        match serde_json::from_str::<HttpWorkerRequest>(&raw) {
            Ok(parsed) => parsed,
            Err(err) => {
                eprintln!("invalid JSON request: {err}");
                return ExitCode::FAILURE;
            }
        }
    };

    let Ok(parsed_url) = reqwest::Url::parse(&req.url) else {
        eprintln!("invalid worker URL");
        return ExitCode::FAILURE;
    };
    if !matches!(parsed_url.scheme(), "http" | "https") {
        eprintln!("worker URL must use http or https");
        return ExitCode::FAILURE;
    }

    let client = match reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            eprintln!("failed to build HTTP client: {err}");
            return ExitCode::FAILURE;
        }
    };

    let result = dispatch_to_worker(
        req,
        DispatchOptions {
            create_worker: || {
                let client = client.clone();
                async move { Ok(HttpWorker { client }) }
            },
            prepare_request: |r: &HttpWorkerRequest| r.clone(),
            is_retired: |err: &HttpWorkerError| err.retired,
            on_retry: |retries_left| {
                eprintln!("worker retired; retrying ({retries_left} retries left)");
            },
            max_retries,
        },
    )
    .await;

    match result {
        Ok((status, response_body)) => {
            println!(
                "{}",
                serde_json::json!({
                    "status": status,
                    "body": response_body,
                })
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("worker dispatch failed: {}", err.message);
            ExitCode::FAILURE
        }
    }
}

/// Parses an ASCII non-negative integer cgroup memory value enforcing `minimum`.
pub fn parse_cgroup_bytes(value: &str, minimum: u64) -> Result<u64, &'static str> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Invalid cgroup memory value");
    }
    let bytes = value
        .parse::<u64>()
        .map_err(|_| "Invalid cgroup memory value")?;
    if bytes < minimum {
        return Err("Invalid cgroup memory value");
    }
    Ok(bytes)
}

/// Extracts `inactive_file <bytes>` from cgroup v2 `memory.stat` text.
pub fn parse_inactive_file_bytes(stat: &str) -> Result<u64, &'static str> {
    for line in stat.lines() {
        let trimmed = line.trim_end_matches([' ', '\t']);
        if let Some(rest) = trimmed.strip_prefix("inactive_file")
            && rest.starts_with([' ', '\t'])
        {
            let value = rest.trim_start_matches([' ', '\t']);
            if !value.is_empty() && !value.contains([' ', '\t']) {
                return parse_cgroup_bytes(value, 0);
            }
        }
    }
    Err("Invalid cgroup memory value")
}

/// Result of inspecting cgroup v2 memory pressure.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MemoryPressureSample {
    DisabledUnlimited,
    DisabledUnavailable {
        reason: String,
    },
    Normal {
        working_set_bytes: u64,
        limit_bytes: u64,
    },
    HighPressure {
        working_set_bytes: u64,
        limit_bytes: u64,
    },
}

/// Evaluates memory pressure from a cgroup v2 directory (normally `/sys/fs/cgroup`).
pub fn evaluate_cgroup_memory_pressure(
    cgroup_dir: &Path,
) -> Result<MemoryPressureSample, io::Error> {
    let max_raw = match std::fs::read_to_string(cgroup_dir.join("memory.max")) {
        Ok(content) => content.trim().to_owned(),
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) =>
        {
            return Ok(MemoryPressureSample::DisabledUnavailable {
                reason: err.to_string(),
            });
        }
        Err(err) => return Err(err),
    };

    if max_raw == "max" {
        return Ok(MemoryPressureSample::DisabledUnlimited);
    }

    let current_raw = match std::fs::read_to_string(cgroup_dir.join("memory.current")) {
        Ok(content) => content.trim().to_owned(),
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) =>
        {
            return Ok(MemoryPressureSample::DisabledUnavailable {
                reason: err.to_string(),
            });
        }
        Err(err) => return Err(err),
    };

    let stat_raw = match std::fs::read_to_string(cgroup_dir.join("memory.stat")) {
        Ok(content) => content,
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) =>
        {
            return Ok(MemoryPressureSample::DisabledUnavailable {
                reason: err.to_string(),
            });
        }
        Err(err) => return Err(err),
    };

    let limit_bytes = parse_cgroup_bytes(&max_raw, 1)
        .map_err(|msg| io::Error::new(io::ErrorKind::InvalidData, msg))?;
    let current_bytes = parse_cgroup_bytes(&current_raw, 0)
        .map_err(|msg| io::Error::new(io::ErrorKind::InvalidData, msg))?;
    let inactive_file_bytes = parse_inactive_file_bytes(&stat_raw)
        .map_err(|msg| io::Error::new(io::ErrorKind::InvalidData, msg))?;

    let working_set_bytes = current_bytes.saturating_sub(inactive_file_bytes);
    if (working_set_bytes as f64) / (limit_bytes as f64) >= PRESSURE_THRESHOLD {
        Ok(MemoryPressureSample::HighPressure {
            working_set_bytes,
            limit_bytes,
        })
    } else {
        Ok(MemoryPressureSample::Normal {
            working_set_bytes,
            limit_bytes,
        })
    }
}

#[cfg(unix)]
fn default_cgroup_dir() -> Option<PathBuf> {
    Some(PathBuf::from("/sys/fs/cgroup"))
}

#[cfg(not(unix))]
fn default_cgroup_dir() -> Option<PathBuf> {
    None
}

/// Runs the memory pressure monitor loop, invoking `on_pressure` when working set exceeds threshold.
/// Returns cleanly if cgroup limits are unlimited, unavailable, or SIGINT is received.
pub async fn start_memory_pressure_loop<F, Fut>(
    cgroup_dir: Option<PathBuf>,
    once: bool,
    mut on_pressure: F,
) -> Result<MemoryPressureSample, String>
where
    F: FnMut(u64, u64) -> Fut,
    Fut: Future<Output = Result<usize, String>>,
{
    let Some(dir) = cgroup_dir.or_else(default_cgroup_dir) else {
        let sample = MemoryPressureSample::DisabledUnavailable {
            reason: "cgroup v2 memory monitoring is only supported on Unix hosts".to_owned(),
        };
        eprintln!(
            "Memory pressure monitor disabled: cgroup v2 memory monitoring is only supported on Unix hosts"
        );
        return Ok(sample);
    };

    let mut error_reported = false;
    let mut active_reported = false;

    loop {
        let mut delay_ms = CHECK_INTERVAL_MS;
        match evaluate_cgroup_memory_pressure(&dir) {
            Ok(sample @ MemoryPressureSample::DisabledUnlimited) => {
                eprintln!("Memory pressure monitor disabled: a finite memory limit is required");
                return Ok(sample);
            }
            Ok(ref sample @ MemoryPressureSample::DisabledUnavailable { ref reason }) => {
                eprintln!("Memory pressure monitor disabled: {reason}");
                return Ok(sample.clone());
            }
            Ok(ref sample @ MemoryPressureSample::Normal { limit_bytes, .. }) => {
                if !active_reported {
                    println!("Memory pressure monitor active (limit {limit_bytes} bytes)");
                    active_reported = true;
                }
                error_reported = false;
                if once {
                    return Ok(sample.clone());
                }
            }
            Ok(
                ref sample @ MemoryPressureSample::HighPressure {
                    working_set_bytes,
                    limit_bytes,
                },
            ) => {
                if !active_reported {
                    println!("Memory pressure monitor active (limit {limit_bytes} bytes)");
                    active_reported = true;
                }
                delay_ms = RETRY_INTERVAL_MS;
                match on_pressure(working_set_bytes, limit_bytes).await {
                    Ok(acknowledged) => {
                        if acknowledged > 0 {
                            eprintln!(
                                "Memory pressure: working set {working_set_bytes} / {limit_bytes} bytes before cleanup; {acknowledged} worker(s) acknowledged retirement"
                            );
                        }
                        error_reported = false;
                    }
                    Err(err) => {
                        if !error_reported {
                            eprintln!("Memory pressure monitor failed; retrying: {err}");
                            error_reported = true;
                        }
                    }
                }
                if once {
                    return Ok(sample.clone());
                }
            }
            Err(err) => {
                delay_ms = RETRY_INTERVAL_MS;
                if !error_reported {
                    eprintln!("Memory pressure monitor failed; retrying: {err}");
                    error_reported = true;
                }
                if once {
                    return Err(err.to_string());
                }
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
            _ = tokio::signal::ctrl_c() => {
                return Ok(MemoryPressureSample::DisabledUnavailable {
                    reason: "interrupted".to_owned(),
                });
            }
        }
    }
}

/// CLI entrypoint for `--memory-pressure`.
pub async fn run_memory_pressure(args: &[String]) -> ExitCode {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        eprintln!(
            "Usage: luminovia-ops --memory-pressure [--once] [--cgroup-dir <PATH>] [--cleanup-url <URL>]"
        );
        return ExitCode::SUCCESS;
    }

    let mut once = false;
    let mut cgroup_dir: Option<PathBuf> = None;
    let mut cleanup_url: Option<String> = None;

    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--once" => once = true,
            "--cgroup-dir" => {
                idx += 1;
                let Some(val) = args.get(idx) else {
                    eprintln!("--cgroup-dir requires a path");
                    return ExitCode::FAILURE;
                };
                cgroup_dir = Some(PathBuf::from(val));
            }
            "--cleanup-url" => {
                idx += 1;
                let Some(val) = args.get(idx) else {
                    eprintln!("--cleanup-url requires a URL");
                    return ExitCode::FAILURE;
                };
                cleanup_url = Some(val.clone());
            }
            other => {
                eprintln!("unknown --memory-pressure option: {other}");
                return ExitCode::FAILURE;
            }
        }
        idx += 1;
    }

    let client = match reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(CLEANUP_TIMEOUT_MS))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            eprintln!("failed to build HTTP client: {err}");
            return ExitCode::FAILURE;
        }
    };

    let result = start_memory_pressure_loop(cgroup_dir, once, |working_set, limit| {
        let client = client.clone();
        let cleanup_url = cleanup_url.clone();
        async move {
            let Some(url) = cleanup_url else {
                return Ok(0);
            };
            let response = client
                .post(&url)
                .json(&serde_json::json!({
                    "working_set_bytes": working_set,
                    "limit_bytes": limit,
                    "cleanup_timeout_ms": CLEANUP_TIMEOUT_MS,
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !response.status().is_success() {
                return Err(format!(
                    "cleanup endpoint returned HTTP {}",
                    response.status()
                ));
            }
            let body: serde_json::Value = response.json().await.unwrap_or_default();
            Ok(body
                .get("acknowledged")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize)
        }
    })
    .await;

    match result {
        Ok(sample) => {
            if once {
                println!("{}", serde_json::to_string(&sample).unwrap_or_default());
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("memory pressure monitor error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Clone)]
    struct MockReq {
        bodyless: bool,
        id: usize,
    }

    impl DispatchRequest for MockReq {
        fn is_bodyless(&self) -> bool {
            self.bodyless
        }
    }

    #[derive(Debug, PartialEq)]
    struct MockErr {
        retired: bool,
        msg: &'static str,
    }

    struct MockWorker {
        fail_retired_until: usize,
        attempt_counter: std::rc::Rc<Cell<usize>>,
    }

    impl WorkerHandle<MockReq, usize, MockErr> for MockWorker {
        async fn dispatch_request(&mut self, req: MockReq) -> Result<usize, MockErr> {
            let count = self.attempt_counter.get() + 1;
            self.attempt_counter.set(count);
            if count <= self.fail_retired_until {
                return Err(MockErr {
                    retired: true,
                    msg: "retired",
                });
            }
            Ok(req.id + count)
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn dispatch_retries_bodyless_requests_up_to_max_retries() {
        let attempts = std::rc::Rc::new(Cell::new(0));
        let mut retries_observed = Vec::new();
        let res = dispatch_to_worker(
            MockReq {
                bodyless: true,
                id: 10,
            },
            DispatchOptions {
                create_worker: || {
                    let attempts = attempts.clone();
                    async move {
                        Ok(MockWorker {
                            fail_retired_until: 2,
                            attempt_counter: attempts,
                        })
                    }
                },
                prepare_request: |r: &MockReq| r.clone(),
                is_retired: |e: &MockErr| e.retired,
                on_retry: |left| retries_observed.push(left),
                max_retries: 2,
            },
        )
        .await;
        assert_eq!(res, Ok(13));
        assert_eq!(retries_observed, vec![2, 1]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn dispatch_never_retries_requests_with_streaming_body() {
        let attempts = std::rc::Rc::new(Cell::new(0));
        let mut retried = false;
        let res = dispatch_to_worker(
            MockReq {
                bodyless: false,
                id: 10,
            },
            DispatchOptions {
                create_worker: || {
                    let attempts = attempts.clone();
                    async move {
                        Ok(MockWorker {
                            fail_retired_until: 1,
                            attempt_counter: attempts,
                        })
                    }
                },
                prepare_request: |r: &MockReq| r.clone(),
                is_retired: |e: &MockErr| e.retired,
                on_retry: |_| retried = true,
                max_retries: 3,
            },
        )
        .await;
        assert_eq!(
            res,
            Err(MockErr {
                retired: true,
                msg: "retired"
            })
        );
        assert!(!retried);
        assert_eq!(attempts.get(), 1);
    }

    #[test]
    fn cgroup_byte_and_pressure_evaluation() {
        assert_eq!(parse_cgroup_bytes("0", 0), Ok(0));
        assert!(parse_cgroup_bytes("0", 1).is_err());
        assert!(parse_cgroup_bytes("12a", 0).is_err());
        assert_eq!(
            parse_inactive_file_bytes("anon 100\ninactive_file 250\n"),
            Ok(250)
        );
        assert!(parse_inactive_file_bytes("anon 100\n").is_err());

        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("memory.max"), "max\n").unwrap();
        assert_eq!(
            evaluate_cgroup_memory_pressure(dir.path()).unwrap(),
            MemoryPressureSample::DisabledUnlimited
        );

        std::fs::write(dir.path().join("memory.max"), "1000\n").unwrap();
        std::fs::write(dir.path().join("memory.current"), "900\n").unwrap();
        std::fs::write(dir.path().join("memory.stat"), "inactive_file 200\n").unwrap();
        assert_eq!(
            evaluate_cgroup_memory_pressure(dir.path()).unwrap(),
            MemoryPressureSample::Normal {
                working_set_bytes: 700,
                limit_bytes: 1000,
            }
        );

        std::fs::write(dir.path().join("memory.current"), "900\n").unwrap();
        std::fs::write(dir.path().join("memory.stat"), "inactive_file 100\n").unwrap();
        assert_eq!(
            evaluate_cgroup_memory_pressure(dir.path()).unwrap(),
            MemoryPressureSample::HighPressure {
                working_set_bytes: 800,
                limit_bytes: 1000,
            }
        );
    }
}
