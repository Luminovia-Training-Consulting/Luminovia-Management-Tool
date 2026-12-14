mod dispatch;
mod removal;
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
    let secret = env::var_os("LUMINOVIA_WORKER_KEY_FILE").ok_or("missing worker key")?;
    let worker = dispatch::Worker::load(family).await?;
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
    if !dir.is_absolute() {
        return Err(SOCKET);
    }
    let meta = fs::symlink_metadata(dir).map_err(|_| SOCKET)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o027 != 0 {
        return Err(SOCKET);
    }
    let socket = dir.join(format!("{}.sock", worker.family()));
    let peer = Arc::new(
        transport::Peer::new(worker, Path::new(&secret)).map_err(|_| "invalid worker key")?,
    );
    let listener = UnixListener::bind(&socket).map_err(|_| SOCKET)?;
    let own = fs::symlink_metadata(&socket).map_err(|_| SOCKET)?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o660)).map_err(|_| SOCKET)?;
    let limit = Arc::new(Semaphore::new(6));
    let mut tasks = JoinSet::new();
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|_| "signal unavailable")?;
    loop {
        tokio::select! {
            _=terminate.recv()=>break,
            _=tokio::signal::ctrl_c()=>break,
            Some(_)=tasks.join_next(),if !tasks.is_empty()=>{},
            connection=listener.accept()=>{
                let (stream,_)=connection.map_err(|_|SOCKET)?;
                let Ok(permit)=limit.clone().try_acquire_owned() else {continue};
                let auth=peer.clone();
                tasks.spawn(async move{
                    let _permit=permit;
                    let _=timeout(Duration::from_secs(12),auth.serve(stream)).await;
                });
            }
        }
    }
    drop(listener);
    if fs::symlink_metadata(&socket)
        .is_ok_and(|m| m.file_type().is_socket() && m.dev() == own.dev() && m.ino() == own.ino())
    {
        fs::remove_file(&socket).map_err(|_| SOCKET)?;
    }
    while tasks.join_next().await.is_some() {}
    Ok(())
}
