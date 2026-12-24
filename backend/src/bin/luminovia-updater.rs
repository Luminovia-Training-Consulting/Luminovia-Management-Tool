//! Host CMS update orchestrator and release packager entrypoint.

#[path = "updater/compose.rs"]
mod compose;
#[path = "updater/config.rs"]
mod config;
#[path = "updater/gateway.rs"]
mod gateway;
mod github {
    use super::config::{
        ALLOWED_REDIRECT_HOSTS, BRANCH, CMS_RELEASE_PREFIX, GITHUB_ACCEPT, GITHUB_API_VERSION,
        GITHUB_USER_AGENT, MAX_GITHUB_API_RESPONSE_BYTES, MAX_MANIFEST_DOWNLOAD_BYTES,
        MAX_REDIRECTS, RELEASE_ASSET_ARCHIVE, RELEASE_ASSET_MANIFEST, REPOSITORY, UpdaterConfig,
        UpdaterError, is_sha40, is_sha256_hex, is_valid_release_tag, validate_url_with_hosts,
    };
    use reqwest::{
        Client, StatusCode, Url,
        header::{ACCEPT, LOCATION, USER_AGENT},
        redirect::Policy,
    };
    use serde::Deserialize;
    use sha2::{Digest, Sha256};
    use std::{path::Path, time::Duration};
    use tokio::io::AsyncWriteExt;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct ReleaseAsset {
        pub(crate) browser_download_url: String,
        #[cfg(test)]
        pub(crate) size: Option<u64>,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct ReleaseCandidate {
        pub(crate) commit: String,
        #[cfg(test)]
        pub(crate) tag_name: String,
        pub(crate) prerelease: bool,
        pub(crate) manifest_asset: ReleaseAsset,
        pub(crate) archive_asset: ReleaseAsset,
    }

    #[cfg(test)]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct LatestRelease {
        pub(crate) commit: String,
        pub(crate) candidate: Option<ReleaseCandidate>,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct DownloadedFile {
        #[cfg(test)]
        pub(crate) bytes_written: u64,
        #[cfg(test)]
        pub(crate) sha256: String,
    }

    #[derive(Debug, Clone)]
    enum UrlPolicy {
        StrictGitHub,
        #[cfg(test)]
        TestLoopback {
            allowed_hosts: Vec<String>,
        },
    }

    impl UrlPolicy {
        fn validate(&self, raw: &str) -> Result<Url, UpdaterError> {
            match self {
                Self::StrictGitHub => validate_url_with_hosts(raw, ALLOWED_REDIRECT_HOSTS, false),
                #[cfg(test)]
                Self::TestLoopback { allowed_hosts } => {
                    let refs: Vec<&str> = allowed_hosts.iter().map(String::as_str).collect();
                    validate_url_with_hosts(raw, &refs, true)
                }
            }
        }
    }

    #[derive(Debug, Deserialize)]
    struct ApiBranchResponse {
        commit: Option<ApiBranchCommit>,
    }

    #[derive(Debug, Deserialize)]
    struct ApiBranchCommit {
        sha: Option<String>,
    }

    #[derive(Debug, Deserialize)]
    struct ApiReleaseResponse {
        tag_name: Option<String>,
        draft: Option<bool>,
        prerelease: Option<bool>,
        immutable: Option<bool>,
        #[serde(default)]
        assets: Vec<ApiReleaseAsset>,
    }

    #[derive(Debug, Deserialize)]
    struct ApiReleaseAsset {
        name: Option<String>,
        state: Option<String>,
        browser_download_url: Option<String>,
        #[cfg(test)]
        size: Option<u64>,
    }

    #[derive(Debug, Deserialize)]
    struct ApiGitRefResponse {
        object: Option<ApiGitObject>,
    }

    #[derive(Debug, Deserialize)]
    struct ApiGitObject {
        #[serde(rename = "type")]
        object_type: Option<String>,
        sha: Option<String>,
    }

    /// Bounded GitHub REST + release download client with proxy disabled and explicit redirect validation.
    #[derive(Debug, Clone)]
    pub(crate) struct GitHubClient {
        api_client: Client,
        download_client: Client,
        api_base_url: String,
        web_base_url: String,
        url_policy: UrlPolicy,
    }

    impl GitHubClient {
        /// Construct a strict production client from `UpdaterConfig`.
        pub(crate) fn new(config: &UpdaterConfig) -> Result<Self, UpdaterError> {
            let policy = UrlPolicy::StrictGitHub;
            policy
                .validate(&config.api_base_url)
                .map_err(|_| UpdaterError::new("github_request_failed"))?;
            policy
                .validate(&config.github_web_base_url)
                .map_err(|_| UpdaterError::new("github_request_failed"))?;
            Self::build(
                config.api_base_url.trim_end_matches('/').to_owned(),
                config.github_web_base_url.trim_end_matches('/').to_owned(),
                config.api_timeout,
                config.download_timeout,
                policy,
            )
        }

        #[cfg(test)]
        pub(crate) fn new_for_test(
            api_base_url: impl Into<String>,
            web_base_url: impl Into<String>,
            allowed_hosts: Vec<String>,
        ) -> Result<Self, UpdaterError> {
            let policy = UrlPolicy::TestLoopback { allowed_hosts };
            let api_base = api_base_url.into().trim_end_matches('/').to_owned();
            let web_base = web_base_url.into().trim_end_matches('/').to_owned();
            policy
                .validate(&api_base)
                .map_err(|_| UpdaterError::new("github_request_failed"))?;
            policy
                .validate(&web_base)
                .map_err(|_| UpdaterError::new("github_request_failed"))?;
            Self::build(
                api_base,
                web_base,
                Duration::from_secs(super::config::GITHUB_API_TIMEOUT_SECS),
                Duration::from_secs(super::config::RELEASE_DOWNLOAD_TIMEOUT_SECS),
                policy,
            )
        }

        fn build(
            api_base_url: String,
            web_base_url: String,
            api_timeout: Duration,
            download_timeout: Duration,
            url_policy: UrlPolicy,
        ) -> Result<Self, UpdaterError> {
            let api_client = Client::builder()
                .tls_backend_rustls()
                .no_proxy()
                .redirect(Policy::none())
                .timeout(api_timeout)
                .build()
                .map_err(|_| UpdaterError::new("github_request_failed"))?;
            let download_client = Client::builder()
                .tls_backend_rustls()
                .no_proxy()
                .redirect(Policy::none())
                .timeout(download_timeout)
                .build()
                .map_err(|_| UpdaterError::new("github_request_failed"))?;
            Ok(Self {
                api_client,
                download_client,
                api_base_url,
                web_base_url,
                url_policy,
            })
        }

        /// Resolve the current `main` branch commit SHA independently of release listing order.
        pub(crate) async fn fetch_main_commit(&self) -> Result<String, UpdaterError> {
            let path = format!("/branches/{BRANCH}");
            let branch: ApiBranchResponse = self
                .fetch_api_json(&path, false)
                .await?
                .ok_or_else(|| UpdaterError::new("invalid_github_main_response"))?;
            let commit = branch
                .commit
                .and_then(|c| c.sha)
                .ok_or_else(|| UpdaterError::new("invalid_github_main_response"))?;
            if !is_sha40(&commit) {
                return Err(UpdaterError::new("invalid_github_main_response"));
            }
            Ok(commit)
        }

        /// Fetch and verify the release and Git tag object bound to `commit`.
        pub(crate) async fn fetch_release_for_commit(
            &self,
            commit: &str,
            require_prerelease: bool,
        ) -> Result<Option<ReleaseCandidate>, UpdaterError> {
            if !is_sha40(commit) {
                return Err(UpdaterError::new("invalid_release_commit"));
            }
            let tag_name = format!("{CMS_RELEASE_PREFIX}{commit}");
            let release_path = format!("/releases/tags/{tag_name}");
            let Some(release) = self
                .fetch_api_json::<ApiReleaseResponse>(&release_path, true)
                .await?
            else {
                return Ok(None);
            };
            if release.draft == Some(true) {
                return Ok(None);
            }
            let returned_tag = release.tag_name.as_deref().unwrap_or("");
            if returned_tag != tag_name || !is_valid_release_tag(returned_tag, commit) {
                return Err(UpdaterError::new("release_tag_identity_mismatch"));
            }
            if release.immutable != Some(true) {
                return Err(UpdaterError::new("automatic_release_must_be_immutable"));
            }
            let prerelease = release.prerelease == Some(true);
            if require_prerelease && (!prerelease || release.draft != Some(false)) {
                return Err(UpdaterError::new(
                    "forward_recovery_requires_release_prerelease",
                ));
            }

            let tag_ref_path = format!("/git/ref/tags/{tag_name}");
            let tag_ref: ApiGitRefResponse = self
                .fetch_api_json(&tag_ref_path, false)
                .await?
                .ok_or_else(|| UpdaterError::new("release_tag_commit_mismatch"))?;
            let obj = tag_ref
                .object
                .ok_or_else(|| UpdaterError::new("release_tag_commit_mismatch"))?;
            if obj.object_type.as_deref() != Some("commit") || obj.sha.as_deref() != Some(commit) {
                return Err(UpdaterError::new("release_tag_commit_mismatch"));
            }

            let archive_asset =
                self.extract_verified_asset(&release.assets, &tag_name, RELEASE_ASSET_ARCHIVE)?;
            let manifest_asset =
                self.extract_verified_asset(&release.assets, &tag_name, RELEASE_ASSET_MANIFEST)?;

            Ok(Some(ReleaseCandidate {
                commit: commit.to_owned(),
                #[cfg(test)]
                tag_name,
                prerelease,
                manifest_asset,
                archive_asset,
            }))
        }

        /// Resolve `main` HEAD and fetch its verified release candidate if published.
        #[cfg(test)]
        pub(crate) async fn fetch_latest_release(&self) -> Result<LatestRelease, UpdaterError> {
            let commit = self.fetch_main_commit().await?;
            let candidate = self.fetch_release_for_commit(&commit, false).await?;
            Ok(LatestRelease { commit, candidate })
        }

        /// Download `cms-release.json` to an exclusive private file within `MAX_MANIFEST_DOWNLOAD_BYTES`.
        pub(crate) async fn download_release_manifest(
            &self,
            url: &str,
            destination: &Path,
        ) -> Result<DownloadedFile, UpdaterError> {
            self.download_bounded(url, destination, MAX_MANIFEST_DOWNLOAD_BYTES, None)
                .await
        }

        /// Download `cms-release.tar.gz` to an exclusive private file within `max_bytes` and verify SHA-256.
        pub(crate) async fn download_release_archive(
            &self,
            url: &str,
            destination: &Path,
            expected_sha256: &str,
            max_bytes: u64,
        ) -> Result<DownloadedFile, UpdaterError> {
            if !is_sha256_hex(expected_sha256) {
                return Err(UpdaterError::new("invalid_release_identity"));
            }
            self.download_bounded(url, destination, max_bytes, Some(expected_sha256))
                .await
        }

        fn extract_verified_asset(
            &self,
            assets: &[ApiReleaseAsset],
            tag_name: &str,
            asset_name: &str,
        ) -> Result<ReleaseAsset, UpdaterError> {
            let expected_url = format!(
                "{}/{REPOSITORY}/releases/download/{tag_name}/{asset_name}",
                self.web_base_url
            );
            let mut matches = assets.iter().filter(|item| {
                item.name.as_deref() == Some(asset_name)
                    && item.state.as_deref() == Some("uploaded")
            });
            let Some(matched) = matches.next() else {
                return Err(UpdaterError::new("missing_or_unsafe_release_asset"));
            };
            if matches.next().is_some() {
                return Err(UpdaterError::new("missing_or_unsafe_release_asset"));
            }
            let Some(url) = matched.browser_download_url.as_deref() else {
                return Err(UpdaterError::new("missing_or_unsafe_release_asset"));
            };
            if url != expected_url {
                return Err(UpdaterError::new("missing_or_unsafe_release_asset"));
            }
            self.url_policy
                .validate(url)
                .map_err(|_| UpdaterError::new("missing_or_unsafe_release_asset"))?;

            Ok(ReleaseAsset {
                browser_download_url: url.to_owned(),
                #[cfg(test)]
                size: matched.size,
            })
        }

        async fn fetch_api_json<T: serde::de::DeserializeOwned>(
            &self,
            path: &str,
            missing_ok: bool,
        ) -> Result<Option<T>, UpdaterError> {
            let initial = format!("{}{path}", self.api_base_url);
            let mut response = self
                .send_with_safe_redirects(&self.api_client, &initial, true, "github_request_failed")
                .await?;

            let status = response.status();
            if missing_ok && status == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !status.is_success() {
                return Err(UpdaterError::new("github_request_failed"));
            }

            if response
                .content_length()
                .is_some_and(|len| len > MAX_GITHUB_API_RESPONSE_BYTES as u64)
            {
                return Err(UpdaterError::new("github_response_too_large"));
            }

            let mut body = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| UpdaterError::new("github_request_failed"))?
            {
                let next_len = body
                    .len()
                    .checked_add(chunk.len())
                    .ok_or_else(|| UpdaterError::new("github_response_too_large"))?;
                if next_len > MAX_GITHUB_API_RESPONSE_BYTES {
                    return Err(UpdaterError::new("github_response_too_large"));
                }
                body.extend_from_slice(&chunk);
            }

            let parsed = serde_json::from_slice::<T>(&body)
                .map_err(|_| UpdaterError::new("github_request_failed"))?;
            Ok(Some(parsed))
        }

        async fn download_bounded(
            &self,
            url: &str,
            destination: &Path,
            max_bytes: u64,
            expected_sha256: Option<&str>,
        ) -> Result<DownloadedFile, UpdaterError> {
            if max_bytes == 0 {
                return Err(UpdaterError::new("release_download_too_large"));
            }

            let mut response = self
                .send_with_safe_redirects(
                    &self.download_client,
                    url,
                    false,
                    "release_download_failed",
                )
                .await?;

            if !response.status().is_success() {
                return Err(UpdaterError::new("release_download_failed"));
            }
            if response.content_length().is_some_and(|len| len > max_bytes) {
                return Err(UpdaterError::new("release_download_too_large"));
            }

            let mut file = create_exclusive_private_file(destination)
                .await
                .map_err(|_| UpdaterError::new("release_download_failed"))?;

            let outcome = stream_verified_to_file(&mut response, &mut file, max_bytes).await;
            match outcome {
                Ok((_bytes_written, actual_sha256)) => {
                    if let Err(err) = async {
                        file.flush().await?;
                        file.sync_all().await
                    }
                    .await
                    {
                        drop(file.into_std().await);
                        let _ = tokio::fs::remove_file(destination).await;
                        let _ = err;
                        return Err(UpdaterError::new("release_download_failed"));
                    }
                    if let Some(expected) = expected_sha256
                        && actual_sha256 != expected
                    {
                        drop(file.into_std().await);
                        let _ = tokio::fs::remove_file(destination).await;
                        return Err(UpdaterError::new("archive_hash_or_size_mismatch"));
                    }
                    drop(file.into_std().await);
                    Ok(DownloadedFile {
                        #[cfg(test)]
                        bytes_written: _bytes_written,
                        #[cfg(test)]
                        sha256: actual_sha256,
                    })
                }
                Err(err) => {
                    drop(file.into_std().await);
                    let _ = tokio::fs::remove_file(destination).await;
                    Err(err)
                }
            }
        }

        async fn send_with_safe_redirects(
            &self,
            client: &Client,
            initial_url: &str,
            is_api: bool,
            transport_error_code: &'static str,
        ) -> Result<reqwest::Response, UpdaterError> {
            let mut current = self.url_policy.validate(initial_url)?;
            for hop in 0..=MAX_REDIRECTS {
                let mut request = client
                    .get(current.clone())
                    .header(USER_AGENT, GITHUB_USER_AGENT);
                if is_api {
                    request = request
                        .header(ACCEPT, GITHUB_ACCEPT)
                        .header("X-GitHub-Api-Version", GITHUB_API_VERSION);
                }
                let response = request
                    .send()
                    .await
                    .map_err(|_| UpdaterError::new(transport_error_code))?;

                if is_redirect_status(response.status()) {
                    if hop == MAX_REDIRECTS {
                        return Err(UpdaterError::new("unsafe_release_redirect"));
                    }
                    let location = response
                        .headers()
                        .get(LOCATION)
                        .and_then(|v| v.to_str().ok())
                        .ok_or_else(|| UpdaterError::new("unsafe_release_redirect"))?;
                    let next_url = current
                        .join(location)
                        .map_err(|_| UpdaterError::new("unsafe_release_redirect"))?;
                    current = self.url_policy.validate(next_url.as_str())?;
                    continue;
                }
                return Ok(response);
            }
            Err(UpdaterError::new("unsafe_release_redirect"))
        }
    }

    fn is_redirect_status(status: StatusCode) -> bool {
        matches!(
            status,
            StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT
        )
    }

    async fn create_exclusive_private_file(path: &Path) -> std::io::Result<tokio::fs::File> {
        let mut opts = tokio::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        opts.open(path).await
    }

    async fn stream_verified_to_file(
        response: &mut reqwest::Response,
        file: &mut tokio::fs::File,
        max_bytes: u64,
    ) -> Result<(u64, String), UpdaterError> {
        let mut total = 0u64;
        let mut hasher = Sha256::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| UpdaterError::new("release_download_failed"))?
        {
            let next_total = total
                .checked_add(chunk.len() as u64)
                .ok_or_else(|| UpdaterError::new("release_download_too_large"))?;
            if next_total > max_bytes {
                return Err(UpdaterError::new("release_download_too_large"));
            }
            file.write_all(&chunk)
                .await
                .map_err(|_| UpdaterError::new("release_download_failed"))?;
            hasher.update(&chunk);
            total = next_total;
        }
        Ok((
            total,
            luminovia_backend::hex::encode_lower(&hasher.finalize()),
        ))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;
        use std::fs;
        use tempfile::TempDir;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        #[derive(Clone)]
        struct MockRoute {
            expected_path: String,
            status: &'static str,
            headers: Vec<(&'static str, String)>,
            body: Vec<u8>,
        }

        async fn spawn_mock_server(
            routes: Vec<MockRoute>,
        ) -> (String, tokio::task::JoinHandle<Vec<String>>) {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            let handle = tokio::spawn(async move {
                let mut seen_requests = Vec::new();
                for route in routes {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let mut raw_req = Vec::new();
                    while !raw_req.ends_with(b"\r\n\r\n") {
                        assert!(raw_req.len() < 8192);
                        raw_req.push(socket.read_u8().await.unwrap());
                    }
                    let req_text = String::from_utf8(raw_req).unwrap();
                    let request_line = req_text.lines().next().unwrap_or("").to_owned();
                    let path = request_line.split_whitespace().nth(1).unwrap_or("");
                    assert_eq!(path, route.expected_path, "request_line={request_line}");
                    seen_requests.push(req_text);

                    let mut head = format!("HTTP/1.1 {}\r\nConnection: close\r\n", route.status);
                    let has_cl = route
                        .headers
                        .iter()
                        .any(|(k, _)| k.eq_ignore_ascii_case("content-length"));
                    for (k, v) in &route.headers {
                        head.push_str(&format!("{k}: {v}\r\n"));
                    }
                    if !has_cl {
                        head.push_str(&format!("Content-Length: {}\r\n", route.body.len()));
                    }
                    head.push_str("\r\n");
                    socket.write_all(head.as_bytes()).await.unwrap();
                    if !route.body.is_empty() {
                        socket.write_all(&route.body).await.unwrap();
                    }
                    let _ = socket.shutdown().await;
                }
                seen_requests
            });
            (origin, handle)
        }

        fn test_client(origin: &str) -> GitHubClient {
            GitHubClient::new_for_test(
                format!("{origin}/repos/{REPOSITORY}"),
                origin.to_owned(),
                vec!["127.0.0.1".to_owned()],
            )
            .unwrap()
        }

        #[tokio::test]
        async fn fetch_latest_release_verifies_commit_tag_and_assets() {
            let commit = "0123456789abcdef0123456789abcdef01234567";
            let tag = format!("{CMS_RELEASE_PREFIX}{commit}");

            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            let archive_url =
                format!("{origin}/{REPOSITORY}/releases/download/{tag}/{RELEASE_ASSET_ARCHIVE}");
            let manifest_url =
                format!("{origin}/{REPOSITORY}/releases/download/{tag}/{RELEASE_ASSET_MANIFEST}");

            let server = tokio::spawn({
                let commit = commit.to_owned();
                let tag = tag.clone();
                let archive_url = archive_url.clone();
                let manifest_url = manifest_url.clone();
                async move {
                    let routes = vec![
                        (
                            format!("/repos/{REPOSITORY}/branches/{BRANCH}"),
                            json!({ "commit": { "sha": commit } }).to_string(),
                        ),
                        (
                            format!("/repos/{REPOSITORY}/releases/tags/{tag}"),
                            json!({
                                "tag_name": tag,
                                "draft": false,
                                "prerelease": false,
                                "immutable": true,
                                "assets": [
                                    {
                                        "name": RELEASE_ASSET_ARCHIVE,
                                        "state": "uploaded",
                                        "browser_download_url": archive_url,
                                        "size": 1024
                                    },
                                    {
                                        "name": RELEASE_ASSET_MANIFEST,
                                        "state": "uploaded",
                                        "browser_download_url": manifest_url,
                                        "size": 512
                                    }
                                ]
                            })
                            .to_string(),
                        ),
                        (
                            format!("/repos/{REPOSITORY}/git/ref/tags/{tag}"),
                            json!({
                                "object": {
                                    "type": "commit",
                                    "sha": commit
                                }
                            })
                            .to_string(),
                        ),
                    ];
                    let mut reqs = Vec::new();
                    for (expected_path, body) in routes {
                        let (mut socket, _) = listener.accept().await.unwrap();
                        let mut raw_req = Vec::new();
                        while !raw_req.ends_with(b"\r\n\r\n") {
                            raw_req.push(socket.read_u8().await.unwrap());
                        }
                        let text = String::from_utf8(raw_req).unwrap();
                        let path = text
                            .lines()
                            .next()
                            .unwrap()
                            .split_whitespace()
                            .nth(1)
                            .unwrap();
                        assert_eq!(path, expected_path);
                        assert!(
                            text.to_ascii_lowercase()
                                .contains("x-github-api-version: 2026-03-10")
                        );
                        reqs.push(text);
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        socket.write_all(resp.as_bytes()).await.unwrap();
                    }
                    reqs
                }
            });

            let client = test_client(&origin);
            let latest = client.fetch_latest_release().await.unwrap();
            assert_eq!(latest.commit, commit);
            let candidate = latest.candidate.unwrap();
            assert_eq!(candidate.tag_name, tag);
            assert_eq!(candidate.archive_asset.browser_download_url, archive_url);
            assert_eq!(candidate.manifest_asset.browser_download_url, manifest_url);
            assert_eq!(candidate.archive_asset.size, Some(1024));
            server.await.unwrap();
        }

        #[tokio::test]
        async fn fetch_latest_release_handles_404_and_rejects_mutable_or_mismatched_releases() {
            let commit = "abcdef0123456789abcdef0123456789abcdef01";
            let tag = format!("{CMS_RELEASE_PREFIX}{commit}");

            // Case 1: 404 release -> candidate: None
            let (origin, handle) = spawn_mock_server(vec![
                MockRoute {
                    expected_path: format!("/repos/{REPOSITORY}/branches/{BRANCH}"),
                    status: "200 OK",
                    headers: vec![],
                    body: json!({ "commit": { "sha": commit } })
                        .to_string()
                        .into_bytes(),
                },
                MockRoute {
                    expected_path: format!("/repos/{REPOSITORY}/releases/tags/{tag}"),
                    status: "404 Not Found",
                    headers: vec![],
                    body: b"{}".to_vec(),
                },
            ])
            .await;
            let latest = test_client(&origin).fetch_latest_release().await.unwrap();
            assert_eq!(latest.commit, commit);
            assert!(latest.candidate.is_none());
            handle.await.unwrap();

            // Case 2: non-immutable release -> rejected
            let (origin, handle) = spawn_mock_server(vec![
                MockRoute {
                    expected_path: format!("/repos/{REPOSITORY}/branches/{BRANCH}"),
                    status: "200 OK",
                    headers: vec![],
                    body: json!({ "commit": { "sha": commit } })
                        .to_string()
                        .into_bytes(),
                },
                MockRoute {
                    expected_path: format!("/repos/{REPOSITORY}/releases/tags/{tag}"),
                    status: "200 OK",
                    headers: vec![],
                    body: json!({
                        "tag_name": tag,
                        "draft": false,
                        "prerelease": false,
                        "immutable": false,
                        "assets": []
                    })
                    .to_string()
                    .into_bytes(),
                },
            ])
            .await;
            assert_eq!(
                test_client(&origin)
                    .fetch_latest_release()
                    .await
                    .unwrap_err(),
                UpdaterError::new("automatic_release_must_be_immutable")
            );
            handle.await.unwrap();

            // Case 3: oversized API response rejected before parsing
            let (origin, handle) = spawn_mock_server(vec![MockRoute {
                expected_path: format!("/repos/{REPOSITORY}/branches/{BRANCH}"),
                status: "200 OK",
                headers: vec![(
                    "Content-Length",
                    (MAX_GITHUB_API_RESPONSE_BYTES + 1).to_string(),
                )],
                body: vec![],
            }])
            .await;
            assert_eq!(
                test_client(&origin)
                    .fetch_latest_release()
                    .await
                    .unwrap_err(),
                UpdaterError::new("github_response_too_large")
            );
            handle.await.unwrap();
        }

        #[tokio::test]
        async fn download_release_archive_verifies_sha256_and_allows_safe_redirects() {
            let payload = b"luminovia-verified-tarball-bytes";
            let expected_sha = luminovia_backend::hex::encode_lower(&Sha256::digest(payload));
            let (origin, handle) = spawn_mock_server(vec![
                MockRoute {
                    expected_path: "/start.tar.gz".to_owned(),
                    status: "302 Found",
                    headers: vec![("Location", "/cdn/release.tar.gz".to_owned())],
                    body: vec![],
                },
                MockRoute {
                    expected_path: "/cdn/release.tar.gz".to_owned(),
                    status: "200 OK",
                    headers: vec![],
                    body: payload.to_vec(),
                },
            ])
            .await;

            let temp = TempDir::new().unwrap();
            let dest = temp.path().join("release.tar.gz");
            let downloaded = test_client(&origin)
                .download_release_archive(
                    &format!("{origin}/start.tar.gz"),
                    &dest,
                    &expected_sha,
                    1024,
                )
                .await
                .unwrap();
            assert_eq!(downloaded.bytes_written, payload.len() as u64);
            assert_eq!(downloaded.sha256, expected_sha);
            assert_eq!(fs::read(&dest).unwrap(), payload);
            handle.await.unwrap();

            // Exclusive creation forbids overwriting an existing file.
            let (origin2, handle2) = spawn_mock_server(vec![MockRoute {
                expected_path: "/cdn/release.tar.gz".to_owned(),
                status: "200 OK",
                headers: vec![],
                body: payload.to_vec(),
            }])
            .await;
            assert_eq!(
                test_client(&origin2)
                    .download_release_archive(
                        &format!("{origin2}/cdn/release.tar.gz"),
                        &dest,
                        &expected_sha,
                        1024,
                    )
                    .await
                    .unwrap_err(),
                UpdaterError::new("release_download_failed")
            );
            handle2.await.unwrap();
        }

        #[tokio::test]
        async fn download_release_archive_rejects_unsafe_redirects_overflow_and_bad_sha() {
            let temp = TempDir::new().unwrap();

            // Case 1: Redirect to untrusted host
            let (origin, handle) = spawn_mock_server(vec![MockRoute {
                expected_path: "/release.tar.gz".to_owned(),
                status: "302 Found",
                headers: vec![(
                    "Location",
                    "https://evil.example.com/malicious.tar.gz".to_owned(),
                )],
                body: vec![],
            }])
            .await;
            let dest1 = temp.path().join("bad-redirect.tar.gz");
            assert_eq!(
                test_client(&origin)
                    .download_release_archive(
                        &format!("{origin}/release.tar.gz"),
                        &dest1,
                        &"0".repeat(64),
                        1024,
                    )
                    .await
                    .unwrap_err(),
                UpdaterError::new("unsafe_release_redirect")
            );
            assert!(!dest1.exists());
            handle.await.unwrap();

            // Case 2: Stream overflow beyond max_bytes removes partial file
            let (origin, handle) = spawn_mock_server(vec![MockRoute {
                expected_path: "/big.tar.gz".to_owned(),
                status: "200 OK",
                headers: vec![],
                body: vec![b'x'; 32],
            }])
            .await;
            let dest2 = temp.path().join("overflow.tar.gz");
            assert_eq!(
                test_client(&origin)
                    .download_release_archive(
                        &format!("{origin}/big.tar.gz"),
                        &dest2,
                        &luminovia_backend::hex::encode_lower(&Sha256::digest([b'x'; 32])),
                        16,
                    )
                    .await
                    .unwrap_err(),
                UpdaterError::new("release_download_too_large")
            );
            assert!(!dest2.exists());
            handle.await.unwrap();

            // Case 3: SHA-256 mismatch deletes downloaded file
            let (origin, handle) = spawn_mock_server(vec![MockRoute {
                expected_path: "/tampered.tar.gz".to_owned(),
                status: "200 OK",
                headers: vec![],
                body: b"tampered".to_vec(),
            }])
            .await;
            let dest3 = temp.path().join("tampered.tar.gz");
            assert_eq!(
                test_client(&origin)
                    .download_release_archive(
                        &format!("{origin}/tampered.tar.gz"),
                        &dest3,
                        &"f".repeat(64),
                        1024,
                    )
                    .await
                    .unwrap_err(),
                UpdaterError::new("archive_hash_or_size_mismatch")
            );
            assert!(!dest3.exists());
            handle.await.unwrap();
        }
    }
}
#[path = "updater/migration.rs"]
mod migration;
#[path = "updater/orchestrator.rs"]
mod orchestrator;
#[path = "updater/packer.rs"]
mod packer;
#[path = "updater/tarball.rs"]
mod tarball;
#[path = "updater/uploads.rs"]
mod uploads;

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    orchestrator::run(&args).await
}
