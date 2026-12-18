//! One private socket, one worker UID and one authenticated command per stream.
//! No process arguments or request fields select an origin or credential.
mod credential;
mod provider;

use hmac::{Hmac, Mac};
use luminovia_backend::identifiers::UserId;
use serde::Deserialize;
use sha2::Sha256;
use std::{
    env, fs,
    io::{self, ErrorKind},
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    time::timeout,
};
use zeroize::Zeroizing;

type Result<T> = io::Result<T>;
const UID: u32 = 10002;
const DIRECTORY: &str = "/run/luminovia-removal-auth";
const SOCKET: &str = "/run/luminovia-removal-auth/auth.sock";
const HEALTH: u8 = 1;
const ABSENT: u8 = 2;
const PRESENT: u8 = 3;

fn denied() -> io::Error {
    ErrorKind::PermissionDenied.into()
}

fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| denied())?
        .as_secs())
}

/// Use only canonical UUIDs. The nil identifier is reserved for health probes.
fn identifier(value: &str) -> Result<UserId> {
    let id = value.parse::<UserId>().map_err(|_| denied())?;
    if id.as_bytes() == &[0; 16] || id.to_string() != value {
        return Err(denied());
    }
    Ok(id)
}

struct Bridge {
    installation: String,
    worker: u32,
    key: Zeroizing<Vec<u8>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Verb {
    Inspect,
    Remove,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Probe {
    Health,
}

/// These tuple lengths are fixed by the Rust removal executor. Health can
/// only perform a single read against the reserved nil UUID.
#[derive(Deserialize)]
#[serde(untagged)]
enum Command {
    Health([Probe; 1]),
    Identity(Verb, String, String, String, String, String, String, u64),
}

impl Bridge {
    /// Bind the MAC to the worker protocol version and a single server nonce.
    fn mac(&self, domain: u8, nonce: &[u8; 32], data: &[u8]) -> Result<Hmac<Sha256>> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key).map_err(|_| denied())?;
        mac.update(&[domain]);
        mac.update(b"removal-auth-v1");
        mac.update(nonce);
        mac.update(data);
        Ok(mac)
    }

    async fn handle(&self, mut stream: UnixStream) -> Result<()> {
        if stream.peer_cred()?.uid() != self.worker {
            return Err(denied());
        }
        let mut nonce = [0u8; 32];
        getrandom::fill(&mut nonce).map_err(|_| denied())?;
        stream.write_all(&nonce).await?;
        let mut proof = [0u8; 32];
        let data = timeout(Duration::from_secs(1), async {
            let length = stream.read_u32().await? as usize;
            if !(1..=1024).contains(&length) {
                return Err(denied());
            }
            stream.read_exact(&mut proof).await?;
            let mut data = Zeroizing::new(vec![0; length]);
            stream.read_exact(&mut data).await?;
            Ok(data)
        })
        .await
        .map_err(|_| denied())??;
        self.mac(1, &nonce, &data)?
            .verify_slice(&proof)
            .map_err(|_| denied())?;
        let (installation, command): (String, Command) =
            serde_json::from_slice(&data).map_err(|_| denied())?;
        if installation != self.installation {
            return Err(denied());
        }
        // Extra bytes and disconnects cancel work. A provider request already
        // in flight remains ambiguous until a later authenticated inspection.
        let mut extra = [0; 1];
        let status = tokio::select! {
            biased;
            _ = stream.read(&mut extra) => return Err(denied()),
            result = self.execute(command) => result?,
        };
        let mut reply = self.mac(2, &nonce, &proof)?;
        reply.update(&[status]);
        stream.write_u8(status).await?;
        stream.write_all(&reply.finalize().into_bytes()).await?;
        stream.shutdown().await
    }

    /// The worker signs its verified actor, session, operation, permit, exact
    /// identity incarnation and a short deadline while holding the SQL locks.
    async fn execute(&self, command: Command) -> Result<u8> {
        let token = credential::bearer(&self.installation)?;
        let Command::Identity(verb, actor, session, operation, permit, target, expected, until) =
            command
        else {
            let Command::Health([Probe::Health]) = command else {
                return Err(denied());
            };
            provider::health(&token).await?;
            return Ok(HEALTH);
        };
        let target = identifier(&target)?;
        identifier(&session)?;
        let clock = now()?;
        if identifier(&actor)? == target
            || identifier(&operation)? == identifier(&permit)?
            || expected.len() != 64
            || !expected
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !(clock + 7..=clock + 12).contains(&until)
        {
            return Err(denied());
        }
        if !provider::present(&token, target, &expected).await? {
            return Ok(ABSENT);
        }
        if matches!(verb, Verb::Inspect) {
            return Ok(PRESENT);
        }
        if now()? + 4 >= until {
            return Err(denied());
        }
        provider::remove(&token, target, &expected).await?;
        Ok(ABSENT)
    }
}

fn check_socket(meta: &fs::Metadata, gid: u32) -> Result<()> {
    if !meta.file_type().is_socket()
        || meta.uid() != UID
        || meta.gid() != gid
        || meta.mode() & 0o7777 != 0o660
    {
        return Err(denied());
    }
    Ok(())
}

/// A directory lock excludes a second owner before reclaiming any stale socket.
/// The directory has no group write permission and is outside all Edge mounts.
pub(super) async fn run() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let health = match args.next() {
        None => false,
        Some(flag) if flag == "--health" && args.next().is_none() => true,
        _ => return Err(denied()),
    };
    let me = UnixStream::pair()?.0.peer_cred()?;
    let gid = me.gid();
    let (dir, meta) = tokio::task::spawn_blocking(|| -> Result<(fs::File, fs::Metadata)> {
        let dir = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(DIRECTORY)?;
        let meta = dir.metadata()?;
        Ok((dir, meta))
    })
    .await
    .map_err(|_| denied())??;
    if me.uid() != UID
        || gid == 0
        || meta.uid() != UID
        || meta.gid() != gid
        || meta.mode() & 0o7777 != 0o750
    {
        return Err(denied());
    }
    let worker = env::var("LUMINOVIA_REMOVAL_UID")
        .map_err(|_| denied())?
        .parse::<u32>()
        .map_err(|_| denied())?;
    let installation = env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| denied())?;
    identifier(&installation)?;
    let key = tokio::task::spawn_blocking(|| credential::read("/run/credentials/auth.key", 64))
        .await
        .map_err(|_| denied())??;
    if matches!(worker, 0 | 10001 | UID | u32::MAX)
        || key.len() != 64
        || !key.iter().all(u8::is_ascii_hexdigit)
    {
        return Err(denied());
    }
    let token = tokio::task::spawn_blocking({
        let installation = installation.clone();
        move || credential::bearer(&installation)
    })
    .await
    .map_err(|_| denied())??;
    if health {
        check_socket(&tokio::fs::symlink_metadata(SOCKET).await?, gid)?;
        return provider::health(&token).await;
    }
    drop(token);
    let bridge = Bridge {
        installation,
        worker,
        key,
    };
    let _dir = tokio::task::spawn_blocking(move || {
        dir.try_lock().map_err(|_| denied())?;
        Ok::<_, io::Error>(dir)
    })
    .await
    .map_err(|_| denied())??;
    match tokio::fs::symlink_metadata(SOCKET).await {
        Ok(meta) => {
            check_socket(&meta, gid)?;
            tokio::fs::remove_file(SOCKET).await?;
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let listener = UnixListener::bind(SOCKET)?;
    tokio::fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o660)).await?;
    check_socket(&tokio::fs::symlink_metadata(SOCKET).await?, gid)?;
    loop {
        let (stream, _) = listener.accept().await?;
        // Every error closes just this connection without emitting a receipt.
        let _ = timeout(Duration::from_secs(7), bridge.handle(stream)).await;
    }
}
