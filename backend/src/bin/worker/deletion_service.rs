//! This gateway gets neither the database passwords nor a Storage/Auth admin key.
//! All mutations are authorized again inside the private removal coordinator.
use super::{
    Bound,
    deletion_http::{self, Service},
    invite_auth::{private_key, uuid},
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
    let service = Arc::new(Service { root, key });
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
    pub(super) async fn read(
        &self,
        token: &str,
        name: &'static str,
        args: &Value,
    ) -> Result<Value, u16> {
        #[cfg(target_os = "linux")]
        {
            use luminovia_backend::invoice_repository::removal;
            if removal::account_read_path(name).is_none() || !args.is_object() {
                return Err(400);
            }
            removal::account_operation(&self.key, token, name, args).await
        }
        #[cfg(not(target_os = "linux"))]
        Err(503)
    }

    pub(super) async fn removal(
        &self,
        token: &str,
        name: &'static str,
        args: &Value,
    ) -> Result<Value, u16> {
        #[cfg(target_os = "linux")]
        {
            let result = luminovia_backend::invoice_repository::removal::account_operation(
                &self.key, token, name, args,
            )
            .await?;
            if !valid_result(&result, name, args) {
                return Err(503);
            }
            Ok(result)
        }
        #[cfg(not(target_os = "linux"))]
        Err(503)
    }
}

fn valid_result(data: &Value, name: &str, args: &Value) -> bool {
    let Some(fields) = data.as_object() else {
        return false;
    };
    if !data["id"].as_str().is_some_and(uuid)
        || !data["kind"].as_str().is_some_and(|s| {
            (1..=40).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_lowercase() || c == b'_')
        })
    {
        return false;
    }
    if name == "deletion_preview" {
        return data["plan_id"].as_str().is_some_and(uuid)
            && args["p_id"]
                .as_str()
                .is_some_and(|id| data["id"] == id.to_ascii_lowercase())
            && data["kind"] == args["p_kind"]
            && data["label"].is_string()
            && data["expires_at"].is_string()
            && data["counts"].is_object()
            && data["blockers"]
                .as_array()
                .is_some_and(|b| data["can_confirm"] == b.is_empty())
            && fields.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "plan_id"
                        | "id"
                        | "kind"
                        | "label"
                        | "counts"
                        | "blockers"
                        | "can_confirm"
                        | "expires_at"
                        | "contact_reassignment"
                        | "course_reference_links"
                )
            });
    }
    fields.len() == 4
        && data["operation_id"].as_str().is_some_and(uuid)
        && matches!(
            data["status"].as_str(),
            Some("pending" | "failed" | "completed")
        )
        && (name == "deletion_confirm"
            || (name == "deletion_execution"
                && args["p_operation_id"]
                    .as_str()
                    .is_some_and(|id| data["operation_id"] == id.to_ascii_lowercase())))
}
