//! Check native uploads on the host before staging or stopping a release.
//! Never send a user document, token or storage credential in a probe.
#[path = "../common/clamd.rs"]
mod clamd;
use super::config::read_environment_file;
use std::{collections::BTreeMap, fs, net::SocketAddr, path::Path};

use clamd::UPLOAD_ENDPOINT as SCANNER;
const WORKER: &str = "upload_worker_configuration_invalid";
const APPROVAL: &str = "upload_approval_missing_or_unsafe";
const SCAN: &str = "upload_scanner_unavailable";

pub(super) fn required(env: &BTreeMap<String, String>, no_edge: bool) -> bool {
    match env.get("PORTAL_RUST_UPLOADS_INGRESS").map(String::as_str) {
        Some(value) => value == "1",
        None => no_edge,
    }
}

fn protected(path: &Path, directory: bool, _uid: u32) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != _uid || meta.mode() & 0o022 != 0 {
            return false;
        }
    }
    if directory {
        meta.is_dir()
    } else {
        meta.is_file()
    }
}

fn configuration(base: &Path, origin: &str, uid: u32) -> Result<SocketAddr, &'static str> {
    if !protected(base, true, uid)
        || !protected(&base.join("documents"), true, uid)
        || !protected(&base.join("documents/uploads.approved"), false, uid)
        || !protected(&base.join("documents/ingress.approved"), false, uid)
    {
        return Err(APPROVAL);
    }
    let path = base.join("workers/files.env");
    if !protected(&base.join("workers"), true, uid) || !protected(&path, false, uid) {
        return Err(WORKER);
    }
    let env = read_environment_file(&path, &["LUMINOVIA_DOCUMENTS_", "LUMINOVIA_UPLOAD_"])
        .map_err(|_| WORKER)?;
    let setting = |name| env.get(name).map(String::as_str);
    if !origin.starts_with("https://")
        || setting("LUMINOVIA_DOCUMENTS_HTTP") != Some("1")
        || setting("LUMINOVIA_DOCUMENTS_ORIGIN") != Some(origin)
        || setting("LUMINOVIA_UPLOAD_CLAMAV_ADDR") != Some(SCANNER)
    {
        return Err(WORKER);
    }
    SCANNER.parse().map_err(|_| WORKER)
}

pub(super) async fn check(origin: &str) -> Result<(), &'static str> {
    let address = configuration(Path::new("/etc/luminovia"), origin, 0)?;
    // PING alone can succeed when VERSION is disabled or signatures are stale.
    match clamd::scan(address, b"Luminovia native upload preflight\n").await {
        Ok((true, _)) => Ok(()),
        _ => Err(SCAN),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_only_to_native_uploads() {
        let mut env = BTreeMap::new();
        assert!(!required(&env, false));
        assert!(required(&env, true));
        env.insert("PORTAL_RUST_UPLOADS_INGRESS".into(), "1".into());
        assert!(required(&env, false));
        env.insert("PORTAL_RUST_UPLOADS_INGRESS".into(), "0".into());
        assert!(!required(&env, false));
    }

    #[test]
    fn validates_approval_and_exact_quoted_worker_settings() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        #[cfg(unix)]
        let uid = rustix::process::geteuid().as_raw();
        #[cfg(not(unix))]
        let uid = 0;
        let origin = "https://portal.example.org";
        fs::create_dir(root.join("workers")).unwrap();
        fs::create_dir(root.join("documents")).unwrap();
        fs::write(root.join("documents/ingress.approved"), "").unwrap();
        let worker = root.join("workers/files.env");
        let approval = root.join("documents/uploads.approved");
        let settings = format!(
            "LUMINOVIA_DOCUMENTS_HTTP=\"1\"\nLUMINOVIA_DOCUMENTS_ORIGIN=\"{origin}\"\nLUMINOVIA_UPLOAD_CLAMAV_ADDR=\"{SCANNER}\"\n"
        );
        fs::write(&worker, &settings).unwrap();
        assert_eq!(configuration(root, origin, uid), Err(APPROVAL));
        fs::write(&approval, "").unwrap();
        assert_eq!(
            configuration(root, origin, uid).unwrap().to_string(),
            SCANNER
        );
        for invalid in [
            settings.replace(SCANNER, "127.0.0.1:3311"),
            settings.replace(origin, "https://other.example.org"),
            settings.replace("HTTP=\"1\"", "HTTP=0"),
            settings.replace("LUMINOVIA_UPLOAD_CLAMAV_ADDR", "MISSING"),
            settings.repeat(2),
        ] {
            fs::write(&worker, invalid).unwrap();
            assert_eq!(configuration(root, origin, uid), Err(WORKER));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            fs::set_permissions(&approval, fs::Permissions::from_mode(0o666)).unwrap();
            assert_eq!(configuration(root, origin, uid), Err(APPROVAL));
            fs::remove_file(&approval).unwrap();
            symlink("ingress.approved", &approval).unwrap();
            assert_eq!(configuration(root, origin, uid), Err(APPROVAL));
        }
    }
}
