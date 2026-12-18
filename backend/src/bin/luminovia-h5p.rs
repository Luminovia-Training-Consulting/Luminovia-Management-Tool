//! Serve the immutable H5P player on an isolated loopback listener.
//! No database, portal credentials or user-controlled filesystem roots.
#[path = "h5p/assets.rs"]
mod assets;
#[path = "h5p/build.rs"]
mod build;
#[path = "h5p/config.rs"]
mod config;
#[path = "h5p/download.rs"]
mod download;
#[path = "h5p/policy.rs"]
mod policy;
#[path = "h5p/routing.rs"]
mod routing;
#[path = "h5p/stream.rs"]
mod stream;

use axum::{
    Router,
    body::{Body, Bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use std::{io, net::Ipv4Addr, sync::Arc};

struct Runtime {
    assets: assets::Assets,
    headers: HeaderMap,
    suffix: String,
    configuration: Bytes,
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

async fn serve(State(runtime): State<Arc<Runtime>>, request: Request) -> Response {
    let path = routing::route(
        request.method(),
        request.uri(),
        request.headers(),
        &runtime.suffix,
    );
    drop(request);
    let result = match path {
        Ok(route) => runtime.content(&route).await,
        Err(status) => Err(status),
    };
    let mut response = Response::new(Body::empty());
    *response.headers_mut() = runtime.headers.clone();
    match result {
        Ok((body, size, mime)) => {
            *response.body_mut() = body;
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
            response
                .headers_mut()
                .insert(header::CONTENT_LENGTH, HeaderValue::from(size));
        }
        Err(status) => *response.status_mut() = status,
    }
    response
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
        axum::serve(socket, Router::new().fallback(serve).with_state(state)).await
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
        fs::rename(root.0.join("launch.mjs"), root.0.join("index.html")).unwrap();
        assert_eq!(fetch("/h5p/").await.status(), StatusCode::BAD_REQUEST);
    }
}
