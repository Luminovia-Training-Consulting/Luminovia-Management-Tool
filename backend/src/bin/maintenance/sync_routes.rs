//! Developer-only regeneration. No database or production services involved.
use super::{BAD, LIMIT, clusters_text, reference_text, routes_text};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

#[derive(PartialEq)]
struct Source {
    path: PathBuf,
    identity: (u64, u64, u32),
    text: String,
}

impl Source {
    fn read(path: PathBuf) -> io::Result<Self> {
        if fs::canonicalize(&path)? != path {
            return Err(io::Error::other("unexpected managed path"));
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 || meta.len() > LIMIT {
            return Err(io::Error::other("unexpected managed file"));
        }
        let mut text = String::new();
        file.take(LIMIT + 1).read_to_string(&mut text)?;
        if text.len() as u64 != meta.len() {
            return Err(io::Error::other("managed file changed"));
        }
        Ok(Self {
            path,
            identity: (meta.dev(), meta.ino(), meta.mode()),
            text,
        })
    }
    fn unchanged(&self) -> io::Result<()> {
        if Self::read(self.path.clone())? != *self {
            return Err(io::Error::other("managed file changed"));
        }
        Ok(())
    }
    fn stage(&self, text: String) -> io::Result<Option<Pending<'_>>> {
        if text.is_empty() || text.len() as u64 > LIMIT {
            return Err(io::Error::other("invalid generated file"));
        }
        if text == self.text {
            return Ok(None);
        }
        let path = self
            .path
            .with_added_extension(format!("{}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        let pending = Pending {
            source: self,
            temp: Some(path),
        };
        file.write_all(text.as_bytes())?;
        file.set_permissions(fs::Permissions::from_mode(self.identity.2 & 0o777))?;
        file.sync_all()?;
        Ok(Some(pending))
    }
}

struct Pending<'a> {
    source: &'a Source,
    temp: Option<PathBuf>,
}
impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if let Some(path) = &self.temp {
            let _ = fs::remove_file(path);
        }
    }
}

fn sync(root: &Path) -> io::Result<()> {
    let gateway = Source::read(root.join("deploy/hostinger/Caddyfile"))?;
    let docs = Source::read(root.join("docs/architecture/revamp/native-api.md"))?;
    let envoy = root.join("deploy/hostinger/selfhost/envoy");
    let clusters = Source::read(envoy.join("cds.yaml"))?;
    let native = Source::read(envoy.join("cds.native.yaml"))?;
    // Validate and stage the full set before publishing any individual file.
    let changes = [
        gateway.stage(routes_text(&gateway.text).map_err(io::Error::other)?)?,
        docs.stage(reference_text().map_err(io::Error::other)?)?,
        native.stage(clusters_text(&clusters.text).map_err(io::Error::other)?)?,
    ];
    for input in [&gateway, &docs, &clusters, &native] {
        input.unchanged()?;
    }
    for mut change in changes.into_iter().flatten() {
        change.source.unchanged()?;
        fs::rename(
            change.temp.as_ref().ok_or_else(|| io::Error::other(BAD))?,
            &change.source.path,
        )?;
        change.temp = None;
    }
    Ok(())
}

pub(crate) fn run() -> Result<(), &'static str> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().ok_or(BAD)?;
    sync(root).map_err(|_| "Could not update managed routes. Check the checkout, matcher structure and concurrent changes.")
}
