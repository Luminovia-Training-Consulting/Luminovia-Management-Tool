//! This gateway gets neither the database passwords nor a Storage/Auth admin key.
//! All mutations are authorized again inside the private removal coordinator.
use super::{
    Bound,
    deletion_http::{self, Service},
    invite_auth::private_key,
    site,
};
use serde_json::Value;
use std::{env, fs, os::unix::fs::PermissionsExt, path::Path, sync::Arc, time::Duration};
use tokio::{task::JoinSet, time::timeout};

pub(super) async fn run() -> Result<(), &'static str> {
    const CONFIG: &str = "invalid deletion gateway";
    let dir = Path::new("/run/luminovia-deletions-http");
    if env::var_os("RUNTIME_DIRECTORY").as_deref() != Some(dir.as_os_str())
        || env::var_os("LUMINOVIA_WORKER_KEY_FILE").is_some()
    {
        return Err(CONFIG);
    }
    let meta = fs::symlink_metadata(dir).map_err(|_| CONFIG)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o027 != 0 {
        return Err(CONFIG);
    }
    let root = site::origin_url(&env::var("LUMINOVIA_DELETIONS_ORIGIN").map_err(|_| CONFIG)?)?;
    let path = env::var_os("LUMINOVIA_DELETIONS_KEY_FILE").ok_or(CONFIG)?;
    let key = private_key(Path::new(&path))?;
    if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CONFIG);
    }
    let templates_only =
        luminovia_backend::invoice_repository::removal::configured_templates_only()
            .map_err(|_| CONFIG)?;
    let service = Arc::new(Service {
        root,
        key,
        templates_only,
    });
    let listener = Bound::bind(dir.join("http.sock"))?;
    let mut tasks = JoinSet::new();
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|_| CONFIG)?;
    let result = loop {
        tokio::select! {
            _=term.recv()=>break Ok(()),
            _=tokio::signal::ctrl_c()=>break Ok(()),
            Some(_)=tasks.join_next(),if !tasks.is_empty()=>{},
            connection=listener.listener.accept(),if tasks.len()<4=>{
                let Ok((stream,_))=connection else {break Err(CONFIG)};
                tasks.spawn(timeout(Duration::from_secs(52),deletion_http::serve(stream,service.clone())));
            }
        }
    };
    drop(listener);
    while tasks.join_next().await.is_some() {}
    result
}

impl Service {
    pub(super) async fn operation(
        &self,
        token: &str,
        name: &'static str,
        args: &Value,
    ) -> Result<Value, u16> {
        #[cfg(target_os = "linux")]
        {
            luminovia_backend::invoice_repository::removal::account_operation(
                self.templates_only,
                &self.key,
                token,
                name,
                args,
            )
            .await
        }
        #[cfg(not(target_os = "linux"))]
        Err(503)
    }
}
