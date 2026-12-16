mod academy_invite;
mod account_create;
mod account_invite;
mod branding_flow;
mod branding_http;
mod branding_input;
mod company_http;
mod company_invite;
mod deletion_flow;
mod deletion_http;
mod deletion_service;
mod dispatch;
mod document_flow;
mod document_http;
mod document_render;
mod document_session;
mod document_store;
mod upload_flow;
mod upload_form;
mod upload_format;
mod upload_lease;
mod upload_scan;
mod upload_status;
mod upload_store;

mod file_download_access;
mod file_download_avatar;
mod file_download_flow;
mod file_download_http;
mod file_download_job;
mod file_download_standard;
mod invite_auth;
mod invite_http;
mod invite_store;
mod login_auth;
mod login_http;
mod response;
mod lti_ags;
mod lti_browser;
mod lti_claims;
mod lti_deep;
mod lti_http;
mod lti_memberships;
mod lti_registration;
mod lti_sign;
mod lti_token;
mod removal;
mod site;
mod transport;

use std::{
    env, fs,
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::{net::UnixListener, sync::Semaphore, task::JoinSet, time::timeout};

// Restrict the socket directory to the operator-created worker directory.
// systemd removes the instance directory on stop. Never unlink a path on startup.
pub async fn run() -> Result<(), &'static str> {
    const SOCKET: &str = "invalid private socket";
    let family = env::var("LUMINOVIA_WORKER").map_err(|_| "missing worker family")?;
    if family == "deletions-http" {
        return deletion_service::run().await;
    }
    if family == "invite-http" {
        return run_invitations().await;
    }
    let secret = env::var_os("LUMINOVIA_WORKER_KEY_FILE").ok_or("missing worker key")?;
    let worker = dispatch::Worker::load(family).await?;
    let branding = switch(worker.family(), "platform", "LUMINOVIA_BRANDING_HTTP")?;
    let documents = switch(worker.family(), "files", "LUMINOVIA_DOCUMENTS_HTTP")?;
    let integration = switch(worker.family(), "integration", "LUMINOVIA_INTEGRATION_HTTP")?;
    let login = switch(worker.family(), "entry", "LUMINOVIA_LOGIN_HTTP")?;
    let lti = switch(worker.family(), "launch", "LUMINOVIA_LTI_HTTP")?;
    let full = switch(worker.family(), "launch", "LUMINOVIA_LTI_FULL_HTTP")?;
    if full && !lti {
        return Err("missing LTI service listener");
    }
    let lti_base = lti
        .then(|| lti_http::Service::load(full))
        .transpose()?
        .map(Arc::new);
    let runtime = env::var_os("RUNTIME_DIRECTORY");
    let dir = runtime
        .as_deref()
        .map_or_else(|| Path::new("/run/luminovia"), Path::new);
    let removal = Path::new("/run/luminovia-edge/removal");
    if (worker.family() == "removal" && dir != removal)
        || (worker.family() != "removal" && dir.starts_with(removal))
        || (matches!(worker.family(), "mail" | "webhook") && dir.starts_with("/run/luminovia-edge"))
        || worker.family() != "mail" && dir.starts_with("/run/luminovia-mail")
        || worker.family() != "webhook" && dir.starts_with("/run/luminovia-webhook")
    {
        return Err(SOCKET);
    }
    if (login || integration || lti || documents || branding)
        && dir != Path::new("/run/luminovia-edge").join(worker.family())
    {
        return Err(SOCKET);
    }
    if !dir.is_absolute() {
        return Err(SOCKET);
    }
    let meta = fs::symlink_metadata(dir).map_err(|_| SOCKET)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o027 != 0 {
        return Err(SOCKET);
    }
    let socket = dir.join(format!("{}.sock", worker.family()));
    let worker = Arc::new(worker);
    let peer = Arc::new(
        transport::Peer::new(worker.clone(), Path::new(&secret))
            .map_err(|_| "invalid worker key")?,
    );
    let auth = login
        .then(login_auth::Auth::load)
        .transpose()?
        .map(Arc::new);
    let branding_service = branding
        .then(|| branding_http::Service::load(worker.clone()))
        .transpose()?
        .map(Arc::new);
    let documents_service = documents
        .then(|| document_http::Service::load(worker.clone()))
        .transpose()?
        .map(Arc::new);
    let listener = Bound::bind(socket)?;
    let http = (login || integration || lti || documents || branding)
        .then(|| Bound::bind(dir.join("http.sock")))
        .transpose()?;
    // Keep room for private IPC even if password exchanges are waiting on Auth.
    let public_capacity = Arc::new(Semaphore::new(if documents || branding {
        1
    } else if login || lti {
        4
    } else {
        6
    }));
    let limit = Arc::new(Semaphore::new(6));
    let mut tasks = JoinSet::new();
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|_| "signal unavailable")?;
    loop {
        tokio::select! {
            _=terminate.recv()=>break,
            _=tokio::signal::ctrl_c()=>break,
            Some(_)=tasks.join_next(),if !tasks.is_empty()=>{},
            connection=listener.listener.accept()=>{
                let (stream,_)=connection.map_err(|_|SOCKET)?;
                let Ok(permit)=limit.clone().try_acquire_owned() else {continue};
                let auth=peer.clone();
                tasks.spawn(async move{
                    let _permit=permit;
                    let _=timeout(Duration::from_secs(12),auth.serve(stream)).await;
                });
            }
            connection=async { match &http { Some(socket) => socket.listener.accept().await, None => std::future::pending().await } }, if !(documents || branding) || (public_capacity.available_permits()>0 && limit.available_permits()>0) =>{
                let (stream,_) = connection.map_err(|_| SOCKET)?;
                let Ok(slot)=public_capacity.clone().try_acquire_owned() else {continue};
                let Ok(permit)=limit.clone().try_acquire_owned() else {continue};
                let shared = worker.clone();
                let auth = auth.clone();
                let base=lti_base.clone();
                let documents=documents_service.clone();
                let branding=branding_service.clone();
                tasks.spawn(async move {
                    let _permits=(slot,permit);
                    if let Some(service)=branding {
                        let _=timeout(Duration::from_secs(45), branding_http::serve(stream,service)).await;
                        return;
                    }
                    if let Some(service)=documents {
                        let _=timeout(Duration::from_secs(210), document_http::serve(stream,service)).await;
                        return;
                    }
                    let _=timeout(Duration::from_secs(if base.is_some(){22}else{12}), async move {
                        match (auth,base) {
                            (Some(auth),_)=>login_http::serve(stream,shared,auth).await,
                            (None,Some(base))=>lti_http::serve(stream,shared,base).await,
                            (None,None)=>company_http::serve(stream,shared).await,
                        }
                    }).await;
                });
            }
        }
    }
    drop(http);
    drop(listener);
    while tasks.join_next().await.is_some() {}
    Ok(())
}

fn switch(family: &str, expected: &str, setting: &str) -> Result<bool, &'static str> {
    match env::var(setting).as_deref() {
        Err(env::VarError::NotPresent) => Ok(false),
        Ok("0") if family == expected => Ok(false),
        Ok("1") if family == expected => Ok(true),
        _ => Err("invalid worker HTTP setting"),
    }
}

// Remove only the inode we bound, including on partial startup failures.
struct Bound {
    listener: UnixListener,
    path: std::path::PathBuf,
    own: fs::Metadata,
}
impl Bound {
    fn bind(path: std::path::PathBuf) -> Result<Self, &'static str> {
        const ERROR: &str = "invalid private socket";
        let listener = UnixListener::bind(&path).map_err(|_| ERROR)?;
        let own = fs::symlink_metadata(&path).map_err(|_| ERROR)?;
        if !own.file_type().is_socket() {
            return Err(ERROR);
        }
        let socket = Self {
            listener,
            path,
            own,
        };
        fs::set_permissions(&socket.path, fs::Permissions::from_mode(0o660)).map_err(|_| ERROR)?;
        Ok(socket)
    }
}
impl Drop for Bound {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path).is_ok_and(|m| {
            m.file_type().is_socket() && m.dev() == self.own.dev() && m.ino() == self.own.ino()
        }) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

// This process speaks HTTP only. It never binds an IPC dispatcher or opens a
// database connection. Its account can contact Auth and the identity worker.
async fn run_invitations() -> Result<(), &'static str> {
    const ERROR: &str = "invalid invitation service";
    const LIMIT: u32 = 6;
    let dir = Path::new("/run/luminovia-invite-http");
    if env::var_os("RUNTIME_DIRECTORY").as_deref() != Some(dir.as_os_str())
        || env::var_os("LUMINOVIA_WORKER_KEY_FILE").is_some()
    {
        return Err(ERROR);
    }
    let meta = fs::symlink_metadata(dir).map_err(|_| ERROR)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o027 != 0 {
        return Err(ERROR);
    }
    let enabled = match env::var("PORTAL_INVITES_ENABLED").as_deref() {
        Ok("true") => true,
        Ok("false") => false,
        _ => return Err(ERROR),
    };

    let accounts = switch(
        "invite-http",
        "invite-http",
        "LUMINOVIA_INVITE_ACCOUNTS_HTTP",
    )?;
    let create = switch("invite-http", "invite-http", "LUMINOVIA_INVITE_CREATE_HTTP")?;
    if create && !accounts {
        return Err(ERROR);
    }
    let store = Arc::new(invite_store::InviteStore::load(create)?);
    let auth = Arc::new(invite_auth::InviteAuth::load(accounts)?);
    let delivery = Arc::new(Semaphore::new(LIMIT as usize));
    let listener = Bound::bind(dir.join("http.sock"))?;
    let mut tasks = JoinSet::new();
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|_| "signal unavailable")?;
    let result = loop {
        tokio::select! {
            _ = terminate.recv() => break Ok(()),
            _ = tokio::signal::ctrl_c() => break Ok(()),
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {},
            connection = listener.listener.accept(), if tasks.len() < 12 => {
                let Ok((stream, _)) = connection else { break Err(ERROR) };
                let request = invite_http::serve(stream, store.clone(), auth.clone(), delivery.clone(), enabled,accounts);
                tasks.spawn(timeout(Duration::from_secs(if accounts {63}else{44}), request));
            }
        }
    };
    drop(listener);
    while tasks.join_next().await.is_some() {}
    // Hyper can drop a response future on disconnect. The detached delivery
    // still owns its permit until the identity worker has recorded the result.
    let _drained = delivery.acquire_many(LIMIT).await.map_err(|_| ERROR)?;
    result
}

/// Reject ambiguous headers before passing credentials to any service.
fn single_header<'a>(headers: &'a hyper::HeaderMap, name: &'static str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    value.to_str().ok()
}

pub(super) fn owned_header(headers: &hyper::HeaderMap, name: &'static str) -> Option<String> {
    single_header(headers, name).map(str::to_owned)
}

#[cfg(test)]
mod header_tests {
    use super::*;
    #[test]
    fn ambiguous_and_invalid_headers_are_never_forwarded() {
        let mut headers = hyper::HeaderMap::new();
        for name in ["origin", "authorization", "content-type"] {
            assert_eq!(single_header(&headers, name), None);
            headers.insert(name, hyper::header::HeaderValue::from_static("first"));
            assert_eq!(single_header(&headers, name), Some("first"));
            headers.append(name, hyper::header::HeaderValue::from_static("second"));
            assert_eq!(owned_header(&headers, name), None);
            headers.insert(
                name,
                hyper::header::HeaderValue::from_bytes(&[0xff]).unwrap(),
            );
            assert_eq!(single_header(&headers, name), None);
        }
    }
}

/// Wire identifiers accept either hex case. Canonical lowercase identifiers
/// used in signed manifests have a separate, stricter contract.
fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod identifier_tests {
    #[test]
    fn wire_uuid_accepts_both_cases_and_requires_all_separators() {
        let id = "e47665a1-a823-4a05-ac77-729327b03923";
        assert!(super::uuid(id));
        assert!(super::uuid(&id.to_uppercase()));
        for invalid in [
            id.replace('-', ""),
            id.replace('-', "_"),
            format!("{id}0"),
            id.replace('e', "g"),
        ] {
            assert!(!super::uuid(&invalid));
        }
    }
}
