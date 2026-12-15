//! Both native consumers talk to the same authenticated mail socket. Standalone
//! services need no rollout flags. An explicit storage-only installation must
//! name its mail worker, and an explicitly disabled worker cannot be used.
use std::{env, io};

pub(super) fn worker_uid() -> io::Result<u32> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid mail worker configuration",
        )
    };
    let flag = |name: &str| match env::var(name).as_deref() {
        Ok("1") => Ok(Some(true)),
        Ok("0") => Ok(Some(false)),
        Err(env::VarError::NotPresent) => Ok(None),
        _ => Err(invalid()),
    };
    let storage = flag("PORTAL_RUST_STORAGE_ONLY")?.unwrap_or(false);
    let worker = flag("PORTAL_RUST_MAIL_WORKER")?;
    if !worker.unwrap_or(!storage) {
        return Err(invalid());
    }
    let raw = env::var("LUMINOVIA_MAIL_WORKER_UID").map_err(|_| invalid())?;
    let uid = raw.parse::<u32>().map_err(|_| invalid())?;
    if uid == 0 || uid == u32::MAX || uid.to_string() != raw {
        return Err(invalid());
    }
    Ok(uid)
}
