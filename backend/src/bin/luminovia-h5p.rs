//! Serve the immutable H5P player on an isolated loopback listener.
//! No database, portal credentials or user-controlled filesystem roots.
#[path = "h5p/assets.rs"]
mod assets;
#[path = "h5p/config.rs"]
mod config;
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

fn main() -> io::Result<()> {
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
