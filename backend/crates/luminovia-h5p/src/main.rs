//! Serve the immutable H5P player on an isolated loopback listener.
//! No database, portal credentials or user-controlled filesystem roots.
mod assets {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    use std::{
        collections::HashMap,
        fs, io,
        path::{Path, PathBuf},
    };

    struct Asset {
        path: PathBuf,
        #[cfg(unix)]
        device: u64,
        #[cfg(unix)]
        inode: u64,
        length: u64,
        #[cfg(unix)]
        changed: (i64, i64),
        #[cfg(not(unix))]
        modified: Option<std::time::SystemTime>,
        mime: &'static str,
    }

    pub(super) struct Assets {
        files: HashMap<String, Asset>,
    }

    impl Assets {
        pub(super) fn load(root: &Path) -> io::Result<Self> {
            let root = fs::canonicalize(root)?;
            let mut files = HashMap::new();
            for name in [
                "index.html",
                "launch.mjs",
                "virtual-files.js",
                "content-policy.mjs",
                "catalogue.json",
            ] {
                register(&root, Path::new(name), name, &mut files)?;
                if !files.contains_key(name) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("missing or invalid H5P asset: {name}"),
                    ));
                }
            }
            for directory in ["player", "libraries"] {
                register_tree(
                    &root,
                    &root.join(directory),
                    Path::new(directory),
                    &mut files,
                )?;
            }
            Ok(Self { files })
        }

        pub(super) async fn open(
            &self,
            route: &str,
        ) -> io::Result<Option<(tokio::fs::File, u64, &'static str)>> {
            let Some(asset) = self.files.get(route) else {
                return Ok(None);
            };
            #[cfg(unix)]
            let file = {
                // O_NOFOLLOW rejects a swapped final-component symlink; O_NONBLOCK
                // prevents a swapped FIFO from hanging the request. The identity check
                // catches replacement of any intermediate path component as well.
                tokio::fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                    .open(&asset.path)
                    .await?
            };
            #[cfg(not(unix))]
            let file = {
                let link_meta = fs::symlink_metadata(&asset.path)?;
                if link_meta.file_type().is_symlink() {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "symlink asset refused",
                    ));
                }
                tokio::fs::OpenOptions::new()
                    .read(true)
                    .open(&asset.path)
                    .await?
            };
            let metadata = file.metadata().await?;
            #[cfg(unix)]
            let unchanged = metadata.is_file()
                && metadata.dev() == asset.device
                && metadata.ino() == asset.inode
                && metadata.len() == asset.length
                && (metadata.ctime(), metadata.ctime_nsec()) == asset.changed;
            #[cfg(not(unix))]
            let unchanged = metadata.is_file()
                && metadata.len() == asset.length
                && metadata.modified().ok() == asset.modified;
            if !unchanged {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "asset changed",
                ));
            }
            Ok(Some((file, metadata.len(), asset.mime)))
        }
    }

    fn register(
        root: &Path,
        relative: &Path,
        route: &str,
        files: &mut HashMap<String, Asset>,
    ) -> io::Result<()> {
        let path = root.join(relative);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        index(path, route, &metadata, files);
        Ok(())
    }

    fn index(
        path: PathBuf,
        route: &str,
        metadata: &fs::Metadata,
        files: &mut HashMap<String, Asset>,
    ) {
        if !metadata.file_type().is_file() {
            return;
        }
        let Some(mime) = super::policy::mime(&path) else {
            return;
        };
        files.insert(
            route.to_owned(),
            Asset {
                path,
                #[cfg(unix)]
                device: metadata.dev(),
                #[cfg(unix)]
                inode: metadata.ino(),
                length: metadata.len(),
                #[cfg(unix)]
                changed: (metadata.ctime(), metadata.ctime_nsec()),
                #[cfg(not(unix))]
                modified: metadata.modified().ok(),
                mime,
            },
        );
    }

    fn register_tree(
        root: &Path,
        directory: &Path,
        relative: &Path,
        files: &mut HashMap<String, Asset>,
    ) -> io::Result<()> {
        if !fs::symlink_metadata(directory)?.file_type().is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid H5P asset directory",
            ));
        }
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let name = entry.file_name();
            let child_relative = relative.join(&name);
            let child = root.join(&child_relative);
            let metadata = fs::symlink_metadata(&child)?;
            if metadata.file_type().is_dir() {
                register_tree(root, &child, &child_relative, files)?;
            } else if metadata.file_type().is_file() {
                let Some(route) = child_relative.to_str() else {
                    continue;
                };
                if !route.contains('\\') {
                    index(child, route, &metadata, files);
                }
            }
        }
        Ok(())
    }
}
mod build;
mod config {
    use std::{env, io, path::PathBuf};
    use url::Url;

    pub(super) struct Config {
        pub(super) portal: String,
        pub(super) suffix: String,
        pub(super) port: u16,
        pub(super) root: PathBuf,
    }

    impl Config {
        pub(super) fn load() -> io::Result<Self> {
            let test_mode = env::var("PORTAL_TEST_MODE").ok().as_deref() == Some("1");
            let port = env::var("LUMINOVIA_H5P_PORT")
                .unwrap_or_else(|_| "6212".to_owned())
                .parse::<u16>()
                .ok()
                .filter(|port| *port > 0 || test_mode)
                .ok_or_else(invalid)?;
            let portal_input = env::var("LUMINOVIA_H5P_PORTAL_ORIGIN").map_err(|_| invalid())?;
            let portal_url = Url::parse(&portal_input).map_err(|_| invalid())?;
            let local_test = test_mode
                && portal_url.scheme() == "http"
                && portal_url.host_str() == Some("127.0.0.1")
                && portal_url.port().is_some();
            if portal_url.origin().ascii_serialization() != portal_input
                || portal_url.username() != ""
                || portal_url.password().is_some()
                || portal_url.query().is_some()
                || portal_url.fragment().is_some()
                || (portal_url.scheme() != "https" && !local_test)
            {
                return Err(invalid());
            }
            let suffix = env::var("LUMINOVIA_H5P_CONTENT_HOST_SUFFIX").unwrap_or_default();
            if !valid_suffix(&suffix) {
                return Err(invalid());
            }
            let hostname = portal_url.host_str().ok_or_else(invalid)?;
            if hostname.ends_with('.')
                || hostname == suffix
                || hostname.ends_with(&format!(".{suffix}"))
            {
                return Err(invalid());
            }
            let root = match env::var_os("LUMINOVIA_H5P_ROOT") {
                Some(path) => PathBuf::from(path),
                None => env::current_dir()?,
            };
            Ok(Self {
                portal: portal_url.origin().ascii_serialization(),
                suffix,
                port,
                root,
            })
        }
    }

    fn valid_suffix(value: &str) -> bool {
        let labels: Vec<_> = value.split('.').collect();
        value.len() <= 253 - 37
            && labels.len() >= 3
            && labels.iter().all(|label| {
                let bytes = label.as_bytes();
                !bytes.is_empty()
                    && bytes.len() <= 63
                    && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
                    && bytes
                        .last()
                        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                    && bytes
                        .iter()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
            })
    }

    fn invalid() -> io::Error {
        io::Error::new(io::ErrorKind::InvalidInput, "invalid H5P configuration")
    }
}
mod download {
    use std::{
        fmt, fs,
        future::Future,
        io,
        path::{Component, Path},
        time::Duration,
    };

    pub(super) const MAX_PACKAGE_BYTES: usize = 8 * 1024 * 1024;
    const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
    const RETRY_DELAYS_MS: [u64; 3] = [2_000, 5_000, 12_000];

    pub(super) const PINNED_SOURCES: [(&str, &str); 4] = [
        (
            "H5P.TrueFalse",
            "088b932daf65e80fbd4bf79332634272ae81760463bf7191ad4aac1921239273",
        ),
        (
            "H5P.MultiChoice",
            "1c60785f1e9b6630b30d4e9bcc4b7ec1c8976f05bf50c41ddbb25e59fd2c8fdb",
        ),
        (
            "H5P.SingleChoiceSet",
            "db11ba42647411182bed2880c95199a98db6dba5134bb038fd416d8e23b96cd8",
        ),
        (
            "H5P.QuestionSet",
            "8b066b98e88a238fae31638ee2c5d12f26707bfb2555a7dbff08609038e68c07",
        ),
    ];

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) enum H5pBuildError {
        SizeExceeded,
        Unavailable {
            library: String,
            status: Option<u16>,
        },
        EmptyBody,
        Network(String),
        DigestMismatch(String),
        InvalidEntry(String),
        ArchiveRejected {
            library: String,
            reason: super::zip_guard::ZipGuardError,
        },
        Conflict(String),
        CatalogueMismatch,
        InvalidArguments(String),
        Io(String),
    }

    impl fmt::Display for H5pBuildError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::SizeExceeded => f.write_str("Upstream H5P package exceeds build bounds"),
                Self::Unavailable { library, status } => match status {
                    Some(code) => {
                        write!(
                            f,
                            "Upstream H5P package {library} is unavailable (HTTP {code})"
                        )
                    }
                    None => write!(
                        f,
                        "Upstream H5P package {library} is unavailable (HTTP undefined)"
                    ),
                },
                Self::EmptyBody => f.write_str("Upstream H5P package has no body"),
                Self::Network(msg) => write!(f, "Upstream H5P package download failed: {msg}"),
                Self::DigestMismatch(library) => {
                    write!(f, "Pinned H5P release content changed for {library}")
                }
                Self::InvalidEntry(library) => {
                    write!(f, "Invalid filename in pinned H5P release {library}")
                }
                Self::ArchiveRejected { library, reason } => {
                    write!(f, "Rejected pinned H5P archive {library}: {reason}")
                }
                Self::Conflict(filename) => {
                    write!(f, "Conflicting pinned copies of {filename}")
                }
                Self::CatalogueMismatch => f.write_str("Pinned library catalogue needs review"),
                Self::InvalidArguments(msg) => f.write_str(msg),
                Self::Io(msg) => f.write_str(msg),
            }
        }
    }

    impl std::error::Error for H5pBuildError {}

    impl From<io::Error> for H5pBuildError {
        fn from(err: io::Error) -> Self {
            Self::Io(err.to_string())
        }
    }

    /// Abstract upstream response for testable bounded downloads.
    pub(super) enum FetchOutcome {
        Ok(Vec<u8>),
        Status(u16),
        EmptyBody,
        Interrupted(String),
        SizeExceeded,
    }

    pub(super) use luminovia_domain::hex::sha256_hex;

    /// Downloads an official H5P package using injectable request and pause hooks.
    pub(super) async fn download_official_package_with<FReq, FutReq, FPause, FutPause>(
        library: &str,
        mut request: FReq,
        mut pause: FPause,
    ) -> Result<Vec<u8>, H5pBuildError>
    where
        FReq: FnMut(String) -> FutReq,
        FutReq: Future<Output = FetchOutcome>,
        FPause: FnMut(u64) -> FutPause,
        FutPause: Future<Output = ()>,
    {
        let url = format!("https://api.h5p.org/v1/content-types/{library}");
        let mut attempt = 0usize;
        loop {
            let wait = RETRY_DELAYS_MS.get(attempt).copied();
            let mut status: Option<u16> = None;
            match request(url.clone()).await {
                FetchOutcome::Ok(bytes) => {
                    if bytes.len() > MAX_PACKAGE_BYTES {
                        return Err(H5pBuildError::SizeExceeded);
                    }
                    return Ok(bytes);
                }
                FetchOutcome::SizeExceeded => return Err(H5pBuildError::SizeExceeded),
                FetchOutcome::EmptyBody => return Err(H5pBuildError::EmptyBody),
                FetchOutcome::Status(code) => {
                    status = Some(code);
                }
                FetchOutcome::Interrupted(msg) => {
                    if wait.is_none() {
                        return Err(H5pBuildError::Network(msg));
                    }
                }
            }
            let retryable_status =
                status.is_none_or(|code| code == 408 || code == 429 || code >= 500);
            let Some(delay_ms) = wait else {
                return Err(H5pBuildError::Unavailable {
                    library: library.to_owned(),
                    status,
                });
            };
            if !retryable_status {
                return Err(H5pBuildError::Unavailable {
                    library: library.to_owned(),
                    status,
                });
            }
            pause(delay_ms).await;
            attempt += 1;
        }
    }

    pub(super) async fn download_official_package(library: &str) -> Result<Vec<u8>, H5pBuildError> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|e| H5pBuildError::Network(e.to_string()))?;

        download_official_package_with(
            library,
            |url| {
                let client = client.clone();
                async move {
                    let mut response = match client.get(&url).send().await {
                        Ok(resp) => resp,
                        Err(err) => {
                            return FetchOutcome::Interrupted(err.to_string());
                        }
                    };
                    if !response.status().is_success() {
                        return FetchOutcome::Status(response.status().as_u16());
                    }
                    if let Some(len) = response.content_length()
                        && len > MAX_PACKAGE_BYTES as u64
                    {
                        return FetchOutcome::SizeExceeded;
                    }
                    let mut buf = Vec::new();
                    loop {
                        match response.chunk().await {
                            Ok(Some(chunk)) => {
                                if buf.len().saturating_add(chunk.len()) > MAX_PACKAGE_BYTES {
                                    return FetchOutcome::SizeExceeded;
                                }
                                buf.extend_from_slice(&chunk);
                            }
                            Ok(None) => {
                                return if buf.is_empty() {
                                    FetchOutcome::EmptyBody
                                } else {
                                    FetchOutcome::Ok(buf)
                                };
                            }
                            Err(err) => return FetchOutcome::Interrupted(err.to_string()),
                        }
                    }
                }
            },
            |ms| tokio::time::sleep(Duration::from_millis(ms)),
        )
        .await
    }

    fn is_valid_library_name(name: &str) -> bool {
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            && !name.contains("..")
    }

    fn validate_output_path(path: &Path) -> Result<(), H5pBuildError> {
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(H5pBuildError::InvalidArguments(
                "Output path must not contain '..'".to_owned(),
            ));
        }
        Ok(())
    }

    pub(super) async fn run_download(args: &[String]) -> Result<(), H5pBuildError> {
        match args {
            [dir_str] => {
                let dir = Path::new(dir_str);
                validate_output_path(dir)?;
                fs::create_dir_all(dir)?;
                for &(library, expected_hash) in &PINNED_SOURCES {
                    let bytes = download_official_package(library).await?;
                    if sha256_hex(&bytes) != expected_hash {
                        return Err(H5pBuildError::DigestMismatch(library.to_owned()));
                    }
                    let target = dir.join(format!("{library}.h5p"));
                    fs::write(&target, &bytes)?;
                    println!("Downloaded {library} -> {}", target.display());
                }
                Ok(())
            }
            [library, output_str] => {
                if !is_valid_library_name(library) {
                    return Err(H5pBuildError::InvalidArguments(format!(
                        "Invalid H5P library name: {library}"
                    )));
                }
                let output = Path::new(output_str);
                validate_output_path(output)?;
                let bytes = download_official_package(library).await?;
                if let Some(&(_, expected_hash)) =
                    PINNED_SOURCES.iter().find(|&&(name, _)| name == library)
                    && sha256_hex(&bytes) != expected_hash
                {
                    return Err(H5pBuildError::DigestMismatch(library.to_owned()));
                }
                if let Some(parent) = output.parent()
                    && !parent.as_os_str().is_empty()
                {
                    fs::create_dir_all(parent)?;
                }
                fs::write(output, &bytes)?;
                println!("Downloaded {library} -> {}", output.display());
                Ok(())
            }
            _ => Err(H5pBuildError::InvalidArguments(
                "Usage: luminovia-h5p --download <output-dir> | <library> <output-file>".to_owned(),
            )),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        #[tokio::test(flavor = "current_thread")]
        async fn retries_temporary_network_and_http_failures_for_same_bounded_request() {
            let sample = b"fictional archive bytes".to_vec();
            let attempts = Arc::new(AtomicUsize::new(0));
            let delays = Arc::new(std::sync::Mutex::new(Vec::new()));

            let result = download_official_package_with(
                "H5P.TrueFalse",
                {
                    let attempts = attempts.clone();
                    let sample = sample.clone();
                    move |url| {
                        let attempts = attempts.clone();
                        let sample = sample.clone();
                        async move {
                            assert_eq!(url, "https://api.h5p.org/v1/content-types/H5P.TrueFalse");
                            let n = attempts.fetch_add(1, Ordering::SeqCst) + 1;
                            match n {
                                1 => FetchOutcome::Interrupted("network interrupted".to_owned()),
                                2 => FetchOutcome::Status(503),
                                3 => FetchOutcome::Status(429),
                                _ => FetchOutcome::Ok(sample),
                            }
                        }
                    }
                },
                {
                    let delays = delays.clone();
                    move |ms| {
                        let delays = delays.clone();
                        async move {
                            delays.lock().unwrap().push(ms);
                        }
                    }
                },
            )
            .await
            .unwrap();

            assert_eq!(result, sample);
            assert_eq!(*delays.lock().unwrap(), vec![2_000, 5_000, 12_000]);
            assert_eq!(attempts.load(Ordering::SeqCst), 4);
        }

        #[tokio::test(flavor = "current_thread")]
        async fn reports_permanent_failures_without_retrying_and_limits_server_failures() {
            for (status, expected_attempts) in [(404u16, 1usize), (503, 4)] {
                let attempts = Arc::new(AtomicUsize::new(0));
                let err = download_official_package_with(
                    "H5P.TrueFalse",
                    {
                        let attempts = attempts.clone();
                        move |_| {
                            let attempts = attempts.clone();
                            async move {
                                attempts.fetch_add(1, Ordering::SeqCst);
                                FetchOutcome::Status(status)
                            }
                        }
                    },
                    |_| async {},
                )
                .await
                .unwrap_err();
                assert_eq!(
                    err.to_string(),
                    format!("Upstream H5P package H5P.TrueFalse is unavailable (HTTP {status})")
                );
                assert_eq!(attempts.load(Ordering::SeqCst), expected_attempts);
            }
        }

        #[tokio::test(flavor = "current_thread")]
        async fn oversized_upstream_archive_fails_before_entering_build_without_retrying() {
            let err = download_official_package_with(
                "H5P.TrueFalse",
                |_| async { FetchOutcome::Ok(vec![0u8; MAX_PACKAGE_BYTES + 1]) },
                |_| async { panic!("size violations must not be retried") },
            )
            .await
            .unwrap_err();
            assert_eq!(err, H5pBuildError::SizeExceeded);
            assert_eq!(err.to_string(), "Upstream H5P package exceeds build bounds");
        }
    }
}
mod policy;
mod routing;
mod stream;
mod zip_guard;

use axum::{
    Router,
    body::{Body, Bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use std::{
    io,
    net::Ipv4Addr,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::sync::Semaphore;

const MAX_CONCURRENT_REQUESTS: usize = 128;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const SHUTDOWN_DRAIN_TIMEOUT: Duration = Duration::from_secs(10);

struct Runtime {
    assets: assets::Assets,
    headers: HeaderMap,
    suffix: String,
    configuration: Bytes,
    concurrency: Arc<Semaphore>,
    request_timeout: Duration,
    shutting_down: Arc<AtomicBool>,
}

type Content = (Body, u64, &'static str);

impl Runtime {
    async fn content(&self, route: &str) -> Result<Content, StatusCode> {
        if route == "configuration.json" {
            return Ok((
                Body::from(self.configuration.clone()),
                self.configuration.len() as u64,
                "application/json",
            ));
        }
        let (file, size, mime) = self
            .assets
            .open(route)
            .await
            .map_err(|_| StatusCode::BAD_REQUEST)?
            .ok_or(StatusCode::NOT_FOUND)?;
        Ok((stream::body(file, size), size, mime))
    }
}

struct PermitBody {
    inner: Body,
    permit: Option<tokio::sync::OwnedSemaphorePermit>,
    idle: Pin<Box<tokio::time::Sleep>>,
    idle_timeout: Duration,
}

impl PermitBody {
    fn new(inner: Body, permit: tokio::sync::OwnedSemaphorePermit, idle_timeout: Duration) -> Self {
        Self {
            inner,
            permit: Some(permit),
            idle: Box::pin(tokio::time::sleep(idle_timeout)),
            idle_timeout,
        }
    }
}

impl http_body::Body for PermitBody {
    type Data = Bytes;
    type Error = axum::Error;

    fn is_end_stream(&self) -> bool {
        self.permit.is_none() || http_body::Body::is_end_stream(&self.inner)
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::Body::size_hint(&self.inner)
    }

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, Self::Error>>> {
        if self.permit.is_none() {
            return Poll::Ready(None);
        }
        match http_body::Body::poll_frame(Pin::new(&mut self.inner), cx) {
            Poll::Ready(Some(Ok(frame))) => {
                let next = tokio::time::Instant::now() + self.idle_timeout;
                self.idle.as_mut().reset(next);
                Poll::Ready(Some(Ok(frame)))
            }
            Poll::Ready(other) => {
                self.permit = None;
                Poll::Ready(other)
            }
            Poll::Pending => {
                if Future::poll(self.idle.as_mut(), cx).is_ready() {
                    self.permit = None;
                    Poll::Ready(Some(Err(axum::Error::new(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "response stream idle timeout",
                    )))))
                } else {
                    Poll::Pending
                }
            }
        }
    }
}

async fn run_with_timeout<T>(
    duration: Duration,
    fut: impl Future<Output = Result<T, StatusCode>>,
) -> Result<T, StatusCode> {
    match tokio::time::timeout(duration, fut).await {
        Ok(result) => result,
        Err(_) => Err(StatusCode::GATEWAY_TIMEOUT),
    }
}

fn error_response(runtime: &Runtime, status: StatusCode) -> Response {
    let mut response = Response::new(Body::empty());
    *response.headers_mut() = runtime.headers.clone();
    *response.status_mut() = status;
    response
}

async fn serve(State(runtime): State<Arc<Runtime>>, request: Request) -> Response {
    if runtime.shutting_down.load(Ordering::Acquire) {
        let mut response = error_response(&runtime, StatusCode::SERVICE_UNAVAILABLE);
        response
            .headers_mut()
            .insert(header::CONNECTION, HeaderValue::from_static("close"));
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        return response;
    }
    let Ok(permit) = runtime.concurrency.clone().try_acquire_owned() else {
        let mut response = error_response(&runtime, StatusCode::SERVICE_UNAVAILABLE);
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        return response;
    };
    let path = routing::route(
        request.method(),
        request.uri(),
        request.headers(),
        &runtime.suffix,
    );
    drop(request);
    let result = run_with_timeout(runtime.request_timeout, async {
        match path {
            Ok(route) => runtime.content(&route).await,
            Err(status) => Err(status),
        }
    })
    .await;
    let mut response = Response::new(Body::empty());
    *response.headers_mut() = runtime.headers.clone();
    match result {
        Ok((body, size, mime)) => {
            *response.body_mut() =
                Body::new(PermitBody::new(body, permit, runtime.request_timeout));
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
            response
                .headers_mut()
                .insert(header::CONTENT_LENGTH, HeaderValue::from(size));
        }
        Err(status) => {
            drop(permit);
            *response.status_mut() = status;
        }
    }
    response
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                let _ = sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}

async fn run_server<F>(
    listener: tokio::net::TcpListener,
    state: Arc<Runtime>,
    shutdown: F,
    drain_timeout: Duration,
) -> io::Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    let (tx, mut rx) = tokio::sync::oneshot::channel::<()>();
    let shutting_down = state.shutting_down.clone();
    let signal = async move {
        shutdown.await;
        shutting_down.store(true, Ordering::Release);
        let _ = tx.send(());
    };
    let app = Router::new().fallback(serve).with_state(state);
    let mut server = std::pin::pin!(
        axum::serve(listener, app)
            .with_graceful_shutdown(signal)
            .into_future()
    );
    tokio::select! {
        biased;
        result = &mut server => result,
        Ok(()) = &mut rx => {
            match tokio::time::timeout(drain_timeout, &mut server).await {
                Ok(result) => result,
                Err(_) => {
                    eprintln!(
                        "H5P runtime shutdown drain timed out after {}s",
                        drain_timeout.as_secs()
                    );
                    Ok(())
                }
            }
        }
    }
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(args) => args,
        Err(_) => {
            eprintln!("arguments must be valid UTF-8");
            return std::process::ExitCode::FAILURE;
        }
    };
    if let Some((cmd, rest)) = args.split_first() {
        match cmd.as_str() {
            "--help" | "-h" => {
                eprintln!(
                    "Usage:\n  luminovia-h5p\n  luminovia-h5p --build [--root <dir>]\n  luminovia-h5p --download <output-dir> | <library> <output-file>"
                );
                return std::process::ExitCode::SUCCESS;
            }
            "--build" => {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .max_blocking_threads(8)
                    .enable_all()
                    .build()
                else {
                    eprintln!("failed to initialize async runtime");
                    return std::process::ExitCode::FAILURE;
                };
                return match runtime.block_on(build::run_build(rest)) {
                    Ok(()) => std::process::ExitCode::SUCCESS,
                    Err(err) => {
                        eprintln!("{err}");
                        std::process::ExitCode::FAILURE
                    }
                };
            }
            "--download" => {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .max_blocking_threads(8)
                    .enable_all()
                    .build()
                else {
                    eprintln!("failed to initialize async runtime");
                    return std::process::ExitCode::FAILURE;
                };
                return match runtime.block_on(download::run_download(rest)) {
                    Ok(()) => std::process::ExitCode::SUCCESS,
                    Err(err) => {
                        eprintln!("{err}");
                        std::process::ExitCode::FAILURE
                    }
                };
            }
            other => {
                eprintln!("unknown option: {other}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }

    if let Err(err) = serve_main() {
        eprintln!("{err}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

fn serve_main() -> io::Result<()> {
    let config = config::Config::load()?;
    let state = Arc::new(Runtime {
        assets: assets::Assets::load(&config.root)?,
        headers: policy::headers(&config.portal)?,
        suffix: config.suffix,
        configuration: serde_json::to_vec(&serde_json::json!({"portalOrigin": config.portal}))?
            .into(),
        concurrency: Arc::new(Semaphore::new(MAX_CONCURRENT_REQUESTS)),
        request_timeout: REQUEST_TIMEOUT,
        shutting_down: Arc::new(AtomicBool::new(false)),
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(8)
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let socket = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, config.port)).await?;
        println!(
            "Isolated H5P runtime listening on loopback port {}",
            socket.local_addr()?.port()
        );
        run_server(socket, state, shutdown_signal(), SHUTDOWN_DRAIN_TIMEOUT).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{Method, Uri};
    use std::{fs, path::PathBuf};
    const SUFFIX: &str = "launch.content.invalid";
    const HOST: &str = "ab123456-0000-4000-8000-000000000001.launch.content.invalid";

    #[test]
    fn only_a_single_launch_host_can_read_assets() {
        let path: Uri = "/h5p/".parse().unwrap();
        let mut headers = HeaderMap::new();
        for host in [
            SUFFIX,
            "invalid.launch.content.invalid",
            "portal.invalid",
            HOST,
        ] {
            headers.insert(header::HOST, HeaderValue::from_static(host));
            assert_eq!(
                routing::route(&Method::GET, &path, &headers, SUFFIX).is_ok(),
                host == HOST
            );
        }
        assert_eq!(
            routing::route(&Method::POST, &path, &headers, SUFFIX),
            Err(StatusCode::NOT_FOUND)
        );
        headers.append(header::HOST, HeaderValue::from_static(HOST));
        assert_eq!(
            routing::route(&Method::GET, &path, &headers, SUFFIX),
            Err(StatusCode::NOT_FOUND)
        );
    }

    #[test]
    fn decoded_paths_are_validated_once() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static(HOST));
        let resolve =
            |path: &str| routing::route(&Method::GET, &path.parse().unwrap(), &headers, SUFFIX);
        assert_eq!(resolve("/h5p/").unwrap(), "index.html");
        assert_eq!(
            resolve("/h5p/player/a%20b.js?v=1").unwrap(),
            "player/a b.js"
        );
        for path in [
            "/h5p/%2e%2e/config",
            "/h5p/%00",
            "/h5p/%ff",
            "/h5p/%2fetc",
            "/h5p/a%5cb",
            "/h5p/%2",
        ] {
            assert_eq!(resolve(path), Err(StatusCode::BAD_REQUEST), "{path}");
        }
    }

    struct Root(PathBuf);
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn assets_and_configuration_are_isolated_and_replacements_are_refused() {
        let path = std::env::temp_dir().join(format!("h5p-fixture-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let root = Root(path);
        for name in [
            "index.html",
            "launch.mjs",
            "virtual-files.js",
            "content-policy.mjs",
            "catalogue.json",
        ] {
            fs::write(root.0.join(name), name).unwrap();
        }
        for directory in ["player", "libraries"] {
            fs::create_dir(root.0.join(directory)).unwrap();
        }
        let portal = "https://portal.example.invalid";
        let runtime = Arc::new(Runtime {
            assets: assets::Assets::load(&root.0).unwrap(),
            headers: policy::headers(portal).unwrap(),
            suffix: SUFFIX.into(),
            configuration: Bytes::from_static(
                br#"{"portalOrigin":"https://portal.example.invalid"}"#,
            ),
            concurrency: Arc::new(Semaphore::new(MAX_CONCURRENT_REQUESTS)),
            request_timeout: REQUEST_TIMEOUT,
            shutting_down: Arc::new(AtomicBool::new(false)),
        });
        let fetch = |path: &str| {
            serve(
                State(runtime.clone()),
                Request::get(path)
                    .header(header::HOST, HOST)
                    .body(Body::empty())
                    .unwrap(),
            )
        };
        for (path, status) in [
            ("/h5p/", 200),
            ("/h5p/configuration.json", 200),
            ("/h5p/missing.js", 404),
        ] {
            let response = fetch(path).await;
            assert_eq!(response.status(), status);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            assert_eq!(
                response.headers()[header::X_CONTENT_TYPE_OPTIONS],
                "nosniff"
            );
            assert!(
                response.headers()["content-security-policy"]
                    .to_str()
                    .unwrap()
                    .contains(&format!("frame-ancestors 'self' {portal};"))
            );
            if status == 200 {
                let length = response.headers()[header::CONTENT_LENGTH]
                    .to_str()
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                let bytes = axum::body::to_bytes(response.into_body(), 1024)
                    .await
                    .unwrap();
                assert_eq!(bytes.len(), length);
                if path.ends_with(".json") {
                    assert_eq!(bytes, runtime.configuration);
                } else {
                    assert_eq!(bytes, "index.html");
                }
            }
        }
        fs::rename(root.0.join("content-policy.mjs"), root.0.join("index.html")).unwrap();
        assert_eq!(fetch("/h5p/").await.status(), StatusCode::BAD_REQUEST);
    }

    fn build_test_runtime(
        concurrency: usize,
        request_timeout: Duration,
    ) -> (tempfile::TempDir, Arc<Runtime>) {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "index.html",
            "launch.mjs",
            "virtual-files.js",
            "content-policy.mjs",
            "catalogue.json",
        ] {
            fs::write(dir.path().join(name), name).unwrap();
        }
        for directory in ["player", "libraries"] {
            fs::create_dir(dir.path().join(directory)).unwrap();
        }
        let portal = "https://portal.example.invalid";
        let runtime = Arc::new(Runtime {
            assets: assets::Assets::load(dir.path()).unwrap(),
            headers: policy::headers(portal).unwrap(),
            suffix: SUFFIX.into(),
            configuration: Bytes::from_static(
                br#"{"portalOrigin":"https://portal.example.invalid"}"#,
            ),
            concurrency: Arc::new(Semaphore::new(concurrency)),
            request_timeout,
            shutting_down: Arc::new(AtomicBool::new(false)),
        });
        (dir, runtime)
    }

    #[tokio::test]
    async fn concurrency_limit_and_shutdown_flag_return_503() {
        let (_dir, runtime) = build_test_runtime(1, Duration::from_secs(5));
        let held = runtime.concurrency.clone().try_acquire_owned().unwrap();
        let req = || {
            Request::get("/h5p/configuration.json")
                .header(header::HOST, HOST)
                .body(Body::empty())
                .unwrap()
        };

        let saturated = serve(State(runtime.clone()), req()).await;
        assert_eq!(saturated.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(saturated.headers()[header::RETRY_AFTER], "1");

        drop(held);
        let ok = serve(State(runtime.clone()), req()).await;
        assert_eq!(ok.status(), StatusCode::OK);
        let _ = axum::body::to_bytes(ok.into_body(), 1024).await.unwrap();
        assert_eq!(runtime.concurrency.available_permits(), 1);

        runtime.shutting_down.store(true, Ordering::Release);
        let draining = serve(State(runtime.clone()), req()).await;
        assert_eq!(draining.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(draining.headers()[header::CONNECTION], "close");
        assert_eq!(draining.headers()[header::RETRY_AFTER], "1");
    }

    #[tokio::test]
    async fn request_timeout_and_stream_idle_timeout_fail_cleanly() {
        let timed_out = run_with_timeout(
            Duration::from_millis(20),
            std::future::pending::<Result<Content, StatusCode>>(),
        )
        .await;
        assert!(matches!(timed_out, Err(StatusCode::GATEWAY_TIMEOUT)));

        struct PendingBody;
        impl http_body::Body for PendingBody {
            type Data = Bytes;
            type Error = axum::Error;

            fn poll_frame(
                self: Pin<&mut Self>,
                _cx: &mut Context<'_>,
            ) -> Poll<Option<Result<http_body::Frame<Bytes>, Self::Error>>> {
                Poll::Pending
            }
        }

        let sem = Arc::new(Semaphore::new(1));
        let permit = sem.clone().try_acquire_owned().unwrap();
        let body = Body::new(PermitBody::new(
            Body::new(PendingBody),
            permit,
            Duration::from_millis(25),
        ));
        assert!(axum::body::to_bytes(body, 64).await.is_err());
        assert_eq!(sem.available_permits(), 1);
    }

    #[tokio::test]
    async fn graceful_shutdown_drains_and_bounds_stalled_connections() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let (_dir_a, runtime_a) = build_test_runtime(8, Duration::from_secs(5));
        let listener_a = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let addr_a = listener_a.local_addr().unwrap();
        let (tx_a, rx_a) = tokio::sync::oneshot::channel::<()>();
        let server_a = tokio::spawn(run_server(
            listener_a,
            runtime_a,
            async move {
                let _ = rx_a.await;
            },
            Duration::from_secs(2),
        ));
        let mut stream_a = tokio::net::TcpStream::connect(addr_a).await.unwrap();
        let raw_req = format!(
            "GET /h5p/configuration.json HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"
        );
        stream_a.write_all(raw_req.as_bytes()).await.unwrap();
        let mut resp_a = Vec::new();
        stream_a.read_to_end(&mut resp_a).await.unwrap();
        assert!(String::from_utf8_lossy(&resp_a).starts_with("HTTP/1.1 200 "));
        let _ = tx_a.send(());
        let drained = tokio::time::timeout(Duration::from_secs(2), server_a)
            .await
            .unwrap()
            .unwrap();
        assert!(drained.is_ok());

        let (_dir_b, runtime_b) = build_test_runtime(8, Duration::from_secs(5));
        let listener_b = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let addr_b = listener_b.local_addr().unwrap();
        let (tx_b, rx_b) = tokio::sync::oneshot::channel::<()>();
        let server_b = tokio::spawn(run_server(
            listener_b,
            runtime_b,
            async move {
                let _ = rx_b.await;
            },
            Duration::from_millis(100),
        ));
        let mut stream_b = tokio::net::TcpStream::connect(addr_b).await.unwrap();
        stream_b.write_all(b"GET /h5p/ HTTP/1.1\r\n").await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        let _ = tx_b.send(());
        let bounded = tokio::time::timeout(Duration::from_secs(2), server_b)
            .await
            .unwrap()
            .unwrap();
        assert!(bounded.is_ok());
        drop(stream_b);
    }
}
