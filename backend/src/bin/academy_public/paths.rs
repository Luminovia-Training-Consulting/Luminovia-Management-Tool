use serde::Deserialize;
use std::collections::HashSet;
const SHELL: [&str; 3] = ["/", "/auth/callback", "/auth/password"];
const FRESH: [&str; 3] = ["/index.html", "/manifest.webmanifest?package=1", "/sw.js"];
const DOWNLOAD: [&str; 5] = [
    "/api/client.ts",
    "/api/client.py",
    "/api/browser-sbom.cdx.json",
    "/api/dependency-licenses.txt",
    "/api/workflows.json",
];
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Probe {
    pub(super) path: String,
    pub(super) size: u64,
    pub(super) digest: String,
}
impl Probe {
    pub(super) fn uncached(&self) -> bool {
        FRESH.contains(&self.path.as_str()) || DOWNLOAD.contains(&self.path.as_str())
    }
}
pub(super) fn validate(probes: &[Probe]) -> Result<(), &'static str> {
    let mut paths = HashSet::new();
    let mut assets = 0;
    let index = probes
        .iter()
        .find(|p| p.path == "/index.html")
        .ok_or("entry_assets")?;
    for p in probes {
        let path = p.path.as_str();
        if !paths.insert(path) || !luminovia_backend::upload_policy::canonical_sha256(&p.digest) {
            return Err("entry_assets");
        }
        if SHELL.contains(&path) {
            if index.digest != p.digest || index.size != p.size {
                return Err("signed_bytes");
            }
        } else if !p.uncached() && path != "/api/openapi.json" {
            let asset = path.strip_prefix("/assets/").ok_or("entry_assets")?;
            if asset.len() > 2048
                || asset.split('/').any(|part| matches!(part, "" | "." | ".."))
                || !asset
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"/-_.~".contains(&c))
            {
                return Err("entry_assets");
            }
            assets += 1;
        }
    }
    if !(1..=16).contains(&assets)
        || !SHELL
            .into_iter()
            .chain(FRESH)
            .chain(["/api/openapi.json"])
            .all(|path| paths.contains(path))
    {
        return Err("entry_assets");
    }
    Ok(())
}
