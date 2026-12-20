//! Archive paths and digest helpers used by both packaging entry points.
#[path = "../common/release_paths.rs"]
pub(crate) mod release_paths;
pub(crate) use luminovia_backend::hex::{is_lower_hex, sha256_hex};

pub(crate) const CONTROLLER: &str = "deploy/hostinger/rust/luminovia-updater";

/// Return `true` when `path` identifies a compiled native host executable in a release tree.
pub(crate) fn is_native_binary_path(path: &str) -> bool {
    if path == "deploy/hostinger/updates/luminovia-release-check" {
        return true;
    }
    let rest = path
        .strip_prefix("deploy/hostinger/rust/")
        .or_else(|| path.strip_prefix("deploy/hostinger/finance/"));
    rest.is_some_and(|name| {
        name.starts_with("luminovia-") && !name.contains('/') && !name.contains('.')
    })
}
