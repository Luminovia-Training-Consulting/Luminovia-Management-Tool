use sha2::{Digest, Sha256};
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

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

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
        let retryable_status = status.is_none_or(|code| code == 408 || code == 429 || code >= 500);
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
