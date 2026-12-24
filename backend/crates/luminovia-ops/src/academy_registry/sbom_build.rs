//! Build-only command. Inputs are local paths supplied by the release operator.
//! Network requests, customer archives and public HTTP never select these paths.
use super::{browser_sbom, sbom_components, sbom_packages, sbom_trace, sbom_workbox};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[cfg(unix)]
use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt};

const INVALID: &str = "Invalid Academy browser inventory input.";
const OUTPUT: &str = "Cannot publish Academy browser inventory.";
const MAX: usize = 16 * 1024 * 1024;
const FONT: &str = "brand/space-grotesk-latin-wght-normal.woff2";
const BOM: &str = "api/browser-sbom.cdx.json";
const NOTICES: &str = "api/dependency-licenses.txt";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    dist: PathBuf,
    trace_path: PathBuf,
    modules: PathBuf,
    package_lock: PathBuf,
    revision: String,
    edition: String,
}

#[cfg(unix)]
fn read(path: &Path) -> Result<Vec<u8>, String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| INVALID)?;
    let meta = file.metadata().map_err(|_| INVALID)?;
    if !meta.is_file() || meta.len() > MAX as u64 {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() > MAX {
        return Err(INVALID.into());
    }
    Ok(bytes)
}
#[cfg(not(unix))]
fn read(_path: &Path) -> Result<Vec<u8>, String> {
    Err("Academy browser inventory generation requires Unix.".into())
}

pub(super) fn read_text(path: &Path) -> Result<String, String> {
    String::from_utf8(read(path)?).map_err(|_| INVALID.into())
}
fn directory(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() || !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        return Err(INVALID.into());
    }
    path.canonicalize().map_err(|_| INVALID.into())
}
pub(super) fn stage(dir: &Path, content: &str) -> Result<tempfile::NamedTempFile, String> {
    if content.len() > MAX {
        return Err(OUTPUT.into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| OUTPUT)?;
    tmp.write_all(content.as_bytes()).map_err(|_| OUTPUT)?;
    Ok(tmp)
}
pub(crate) fn run() -> Result<(), String> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() > 65536 {
        return Err(INVALID.into());
    }
    let Request {
        dist,
        trace_path,
        modules,
        package_lock,
        revision,
        edition,
    } = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if !matches!(
        edition.as_str(),
        "customer-managed" | "customer-self-hosted"
    ) || revision.len() != 40
        || !revision
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        || !trace_path.is_absolute()
        || !package_lock.is_absolute()
    {
        return Err(INVALID.into());
    }
    let dist = directory(&dist)?;
    let modules = directory(&modules)?;
    // Build output, trace and staged lock share a private parent. The npm
    // installation belongs to the source checkout and is read-only here.
    let parent = dist
        .parent()
        .filter(|p| p.parent().is_some())
        .ok_or(INVALID)?;
    for input in [&trace_path, &package_lock] {
        let resolved = input.canonicalize().map_err(|_| INVALID)?;
        if !resolved.starts_with(parent) || resolved.starts_with(&dist) {
            return Err(INVALID.into());
        }
    }
    if dist.starts_with(&modules) || modules.starts_with(&dist) {
        return Err(INVALID.into());
    }
    let api = directory(&dist.join("api"))?;
    directory(&dist.join("brand"))?;
    let mut trace: BTreeMap<String, Vec<String>> =
        serde_json::from_slice(&read(&trace_path)?).map_err(|_| INVALID)?;
    let lock = serde_json::from_slice(&read(&package_lock)?).map_err(|_| INVALID)?;
    let workers = sbom_workbox::collect(&dist, &mut trace)?;
    let groups = sbom_trace::packages(trace)?;
    let mut files = std::collections::BTreeSet::new();
    let mut packages = Vec::with_capacity(groups.len());
    let mut budget = MAX;
    for (path, assets) in groups {
        for asset in &assets {
            if asset.len() > 1024
                || !matches!(asset.as_str(), "sw.js")
                    && !asset.starts_with("workbox-")
                    && !asset.starts_with("assets/")
            {
                return Err(INVALID.into());
            }
            files.insert(asset.clone());
        }
        let package = sbom_packages::load(&modules, &lock, path, assets)?;
        for notice in &package.notices {
            budget = budget.checked_sub(notice.len()).ok_or(INVALID)?;
        }
        packages.push(package);
    }
    for path in files.iter() {
        let asset = dist.join(path);
        if !fs::symlink_metadata(&asset).is_ok_and(|m| m.is_file())
            || !asset.canonicalize().is_ok_and(|p| p.starts_with(&dist))
        {
            return Err(INVALID.into());
        }
    }
    let font = read(&dist.join(FONT))?;
    let font_notice = read_text(&dist.join("brand/space-grotesk-OFL.txt"))?;
    let (bom, notices) =
        sbom_components::render(&revision, &edition, packages, &font, &font_notice)?;
    // Run the same linkage and notice-digest checks used at archive installation.
    let mut shipped: BTreeMap<&str, &[u8]> =
        files.iter().map(|name| (name.as_str(), &[][..])).collect();
    shipped.insert(FONT, &font);
    shipped.insert(BOM, bom.as_bytes());
    shipped.insert(NOTICES, notices.as_bytes());
    browser_sbom::validate(&shipped, &revision, &edition)?;
    let bom_tmp = stage(&api, &bom)?;
    let notices_tmp = stage(&api, &notices)?;
    let bom_path = dist.join(BOM);
    bom_tmp.persist_noclobber(&bom_path).map_err(|_| OUTPUT)?;
    if notices_tmp.persist_noclobber(dist.join(NOTICES)).is_err() {
        let _ = fs::remove_file(bom_path);
        return Err(OUTPUT.into());
    }
    sbom_workbox::finish(workers)?;
    println!("ok");
    Ok(())
}
