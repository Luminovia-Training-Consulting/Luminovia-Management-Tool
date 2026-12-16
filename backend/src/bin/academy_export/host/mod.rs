//! Linux-only, offline handover. Pin the source IDs and installation before
//! the first database read, then recheck them before publishing ciphertext.
mod encryption;
mod inventory;
mod process;
mod runtime;
#[cfg(test)]
mod tests;

use super::{archive, invalid};
use process::capture;
use serde_json::{Value, json};
use std::{
    cell::OnceCell,
    ffi::{OsStr, OsString},
    io::{self, BufRead, Read},
    path::Path,
    process::Command,
};

const STORAGE_BINARY: &str = "/usr/local/libexec/luminovia/luminovia-storage-export";

fn uid() -> io::Result<u32> {
    std::fs::read_to_string("/proc/self/status")?
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|values| values.split_ascii_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)
}

fn command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(not(test))]
    let path = OsString::from("/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin");
    #[cfg(test)]
    let path = std::env::var_os("PATH").unwrap_or_default();
    cmd.env_clear().env("PATH", path).env("LC_ALL", "C");
    cmd
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Containers {
    db: String,
    storage: String,
}

pub(super) trait Source {
    fn containers(&self, root: &Path, id: &str) -> io::Result<Containers>;
    fn database<T>(&self, consume: impl FnOnce(&mut dyn BufRead) -> io::Result<T>)
    -> io::Result<T>;
    fn object<T>(
        &self,
        path: &str,
        consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
    ) -> io::Result<T>;
}

struct Docker(OnceCell<Containers>);
impl Source for Docker {
    fn containers(&self, root: &Path, id: &str) -> io::Result<Containers> {
        let current = inventory::check(root, id)?;
        self.0.get_or_init(|| current.clone());
        Ok(current)
    }
    fn database<T>(
        &self,
        consume: impl FnOnce(&mut dyn BufRead) -> io::Result<T>,
    ) -> io::Result<T> {
        process::database(&self.0.get().ok_or_else(invalid)?.db, consume)
    }
    fn object<T>(
        &self,
        path: &str,
        consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
    ) -> io::Result<T> {
        process::object(&self.0.get().ok_or_else(invalid)?.storage, path, consume)
    }
}

fn export(
    root: &Path,
    id: &str,
    release: &str,
    recipient: &str,
    source: &impl Source,
) -> io::Result<Value> {
    let _lock = runtime::lock(root)?;
    let edition = runtime::check(root, id, release)?;
    let original = source.containers(root, id)?;
    let (path, sha256) = encryption::publish(
        root,
        recipient,
        |out| archive::pack(source, out, id, &edition, release),
        || {
            if runtime::check(root, id, release)? != edition
                || source.containers(root, id)? != original
            {
                return Err(invalid());
            }
            Ok(())
        },
    )?;
    Ok(
        json!({"installation_id":id,"release":release,"format":"luminovia-academy-export/1","export":path,"sha256":sha256}),
    )
}

pub(crate) fn run(args: &[OsString]) -> io::Result<Value> {
    let [root, id, release, flag, recipient] = args else {
        return Err(invalid());
    };
    if flag != "--recipient" || uid()? != 0 {
        return Err(invalid());
    }
    inventory::protected_binary(&std::env::current_exe()?)?;
    export(
        Path::new(root),
        id.to_str().ok_or_else(invalid)?,
        release.to_str().ok_or_else(invalid)?,
        recipient.to_str().ok_or_else(invalid)?,
        &Docker(OnceCell::new()),
    )
}
