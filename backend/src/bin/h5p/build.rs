use super::download::{
    H5pBuildError, MAX_PACKAGE_BYTES, PINNED_SOURCES, download_official_package, sha256_hex,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::{self, File},
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
};
use zip::ZipArchive;

const MAX_ENTRY_BYTES: usize = 32 * 1024 * 1024;

const STATIC_FILES: [&str; 4] = [
    "index.html",
    "launch.mjs",
    "virtual-files.js",
    "content-policy.mjs",
];

#[derive(Debug, Deserialize, Serialize)]
struct LibraryCatalogue {
    playable: Vec<String>,
    installed: Vec<String>,
}

fn is_library_folder(name: &str) -> bool {
    let Some((prefix, version)) = name.rsplit_once('-') else {
        return false;
    };
    let Some((major, minor)) = version.split_once('.') else {
        return false;
    };
    if major.is_empty()
        || minor.is_empty()
        || !major.bytes().all(|b| b.is_ascii_digit())
        || !minor.bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    if prefix == "FontAwesome" || prefix == "jQuery.ui" {
        return true;
    }
    let rest = prefix
        .strip_prefix("H5P.")
        .or_else(|| prefix.strip_prefix("H5PEditor."));
    rest.is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn is_safe_part(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_allowed_asset_ext(filename: &str) -> bool {
    let Some((_, ext)) = filename.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "js" | "css"
            | "json"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "svg"
            | "woff"
            | "woff2"
            | "ttf"
            | "eot"
            | "mp3"
            | "ogg"
            | "wav"
            | "txt"
            | "md"
            | "map"
    )
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), H5pBuildError> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(H5pBuildError::Io(format!(
            "missing or symlinked directory: {}",
            src.display()
        )));
    }
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let child_src = entry.path();
        let child_dst = dst.join(entry.file_name());
        let child_meta = fs::symlink_metadata(&child_src)?;
        if child_meta.file_type().is_symlink() {
            return Err(H5pBuildError::Io(format!(
                "refusing symlinked asset: {}",
                child_src.display()
            )));
        }
        if child_meta.is_dir() {
            copy_dir_recursive(&child_src, &child_dst)?;
        } else if child_meta.is_file() {
            fs::copy(&child_src, &child_dst)?;
        }
    }
    Ok(())
}

fn set_private_dir_mode(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn set_private_file_mode(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn read_regular_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, H5pBuildError> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > limit as u64 {
        return Err(H5pBuildError::Io(format!(
            "invalid archive file {}",
            path.display()
        )));
    }
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(H5pBuildError::SizeExceeded);
    }
    Ok(bytes)
}

pub(super) fn build_runtime_from_archives(
    root: &Path,
    output: &Path,
    archives: &BTreeMap<String, Vec<u8>>,
    test_sample: Option<&Path>,
) -> Result<usize, H5pBuildError> {
    let mut catalogue = BTreeSet::new();
    let mut written: BTreeMap<String, String> = BTreeMap::new();
    let mut verified_sample: Option<&[u8]> = None;

    for &(library, expected_hash) in &PINNED_SOURCES {
        let bytes = archives
            .get(library)
            .ok_or_else(|| H5pBuildError::DigestMismatch(library.to_owned()))?;
        if sha256_hex(bytes) != expected_hash {
            return Err(H5pBuildError::DigestMismatch(library.to_owned()));
        }
        if test_sample.is_some() && library == "H5P.TrueFalse" {
            verified_sample = Some(bytes.as_slice());
        }
        let mut zip = ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| H5pBuildError::Io(format!("invalid H5P zip {library}: {e}")))?;
        for idx in 0..zip.len() {
            let mut entry = zip
                .by_index(idx)
                .map_err(|e| H5pBuildError::Io(format!("invalid H5P zip entry {library}: {e}")))?;
            if entry.is_dir() {
                continue;
            }
            let name = entry
                .name()
                .map_err(|e| {
                    H5pBuildError::Io(format!("invalid H5P zip entry name {library}: {e}"))
                })?
                .into_owned();
            let parts: Vec<&str> = name.split('/').collect();
            if parts.len() < 2 || !is_library_folder(parts[0]) {
                continue;
            }
            if parts.iter().any(|part| !is_safe_part(part)) {
                return Err(H5pBuildError::InvalidEntry(library.to_owned()));
            }
            if !is_allowed_asset_ext(&name) {
                continue;
            }
            if entry.size() > MAX_ENTRY_BYTES as u64 {
                return Err(H5pBuildError::SizeExceeded);
            }
            let mut data = Vec::with_capacity(entry.size() as usize);
            (&mut entry)
                .take((MAX_ENTRY_BYTES + 1) as u64)
                .read_to_end(&mut data)?;
            if data.len() > MAX_ENTRY_BYTES {
                return Err(H5pBuildError::SizeExceeded);
            }
            let digest = sha256_hex(&data);
            if let Some(prev) = written.get(&name) {
                if prev != &digest {
                    return Err(H5pBuildError::Conflict(name));
                }
                continue;
            }
            if parts.len() == 2 && parts[1] == "library.json" {
                catalogue.insert(parts[0].to_owned());
            }
            let mut target = output.join("libraries");
            for part in &parts {
                target.push(part);
            }
            written.insert(name, digest);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&target, &data)?;
        }
    }

    let player = root.join("node_modules/h5p-standalone/dist");
    copy_dir_recursive(&player, &output.join("player"))?;
    for name in STATIC_FILES {
        fs::copy(root.join(name), output.join(name))?;
    }

    let declared_raw = fs::read_to_string(root.join("library-catalogue.json"))?;
    let declared: LibraryCatalogue =
        serde_json::from_str(&declared_raw).map_err(|_| H5pBuildError::CatalogueMismatch)?;
    let actual: Vec<String> = catalogue.iter().cloned().collect();
    if actual != declared.installed
        || declared
            .playable
            .iter()
            .any(|name| !catalogue.contains(name))
    {
        return Err(H5pBuildError::CatalogueMismatch);
    }
    let serialized = serde_json::to_vec(&declared).map_err(|_| H5pBuildError::CatalogueMismatch)?;
    fs::write(output.join("catalogue.json"), serialized)?;

    if let (Some(sample_path), Some(bytes)) = (test_sample, verified_sample) {
        if let Some(parent) = sample_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(sample_path, bytes)?;
        set_private_file_mode(sample_path)?;
    }

    Ok(catalogue.len())
}

async fn load_pinned_archives(
    cache_dir: Option<&Path>,
) -> Result<BTreeMap<String, Vec<u8>>, H5pBuildError> {
    let mut archives = BTreeMap::new();
    for &(library, expected_hash) in &PINNED_SOURCES {
        let bytes = if let Some(dir) = cache_dir {
            let path = dir.join(format!("{library}.h5p"));
            read_regular_bounded(&path, MAX_PACKAGE_BYTES)?
        } else {
            download_official_package(library).await?
        };
        if sha256_hex(&bytes) != expected_hash {
            return Err(H5pBuildError::DigestMismatch(library.to_owned()));
        }
        archives.insert(library.to_owned(), bytes);
    }
    Ok(archives)
}

fn resolve_h5p_root(explicit: Option<&Path>) -> Result<PathBuf, H5pBuildError> {
    if let Some(dir) = explicit {
        return Ok(dir.to_path_buf());
    }
    let cwd = env::current_dir()?;
    if cwd.join("library-catalogue.json").is_file() {
        return Ok(cwd);
    }
    let nested = cwd.join("deploy/lms-content/h5p");
    if nested.join("library-catalogue.json").is_file() {
        return Ok(nested);
    }
    Err(H5pBuildError::InvalidArguments(
        "Unable to locate deploy/lms-content/h5p; pass --root <path>.".to_owned(),
    ))
}

pub(super) async fn run_build(args: &[String]) -> Result<(), H5pBuildError> {
    let mut root_arg: Option<PathBuf> = None;
    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--root" => {
                idx += 1;
                let Some(val) = args.get(idx) else {
                    return Err(H5pBuildError::InvalidArguments(
                        "--root requires a directory path".to_owned(),
                    ));
                };
                root_arg = Some(PathBuf::from(val));
            }
            other => {
                return Err(H5pBuildError::InvalidArguments(format!(
                    "Unknown --build argument: {other}"
                )));
            }
        }
        idx += 1;
    }

    let root = resolve_h5p_root(root_arg.as_deref())?;
    let cache_dir = env::var_os("LUMINOVIA_H5P_BUILD_ARCHIVE_DIRECTORY")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let test_sample = if env::var("PORTAL_TEST_MODE").ok().as_deref() == Some("1") {
        env::var_os("LUMINOVIA_H5P_BUILD_TEST_SAMPLE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    } else {
        None
    };

    let archives = load_pinned_archives(cache_dir.as_deref()).await?;

    let root_for_task = root.clone();
    let dist = tokio::task::spawn_blocking(move || -> Result<(usize, PathBuf), H5pBuildError> {
        let dist = root_for_task.join("dist");
        let work = root_for_task.join(".local");
        fs::create_dir_all(&work)?;
        set_private_dir_mode(&work)?;
        let stage = tempfile::Builder::new()
            .prefix("h5p-build-")
            .tempdir_in(&work)?;
        let output = stage.path().join("dist");
        let previous = stage.path().join("previous");
        fs::create_dir_all(&output)?;

        let library_count = build_runtime_from_archives(
            &root_for_task,
            &output,
            &archives,
            test_sample.as_deref(),
        )?;

        let mut retain_previous = false;
        match fs::rename(&dist, &previous) {
            Ok(()) => retain_previous = true,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        if let Err(err) = fs::rename(&output, &dist) {
            if retain_previous
                && let Err(restore_err) = fs::rename(&previous, &dist)
            {
                let preserved = stage.keep();
                return Err(H5pBuildError::Io(format!(
                    "H5P runtime replacement failed ({err}; restore failed: {restore_err}). Prior output remains in {}",
                    preserved.join("previous").display()
                )));
            }
            return Err(err.into());
        }
        Ok((library_count, dist))
    })
    .await
    .map_err(|e| H5pBuildError::Io(e.to_string()))??;

    println!(
        "Built trusted H5P runtime and {} pinned libraries in {}",
        dist.0,
        dist.1.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    #[test]
    fn library_folder_and_part_validation() {
        assert!(is_library_folder("H5P.TrueFalse-1.8"));
        assert!(is_library_folder("H5PEditor.DragQuestion-1.10"));
        assert!(is_library_folder("FontAwesome-4.5"));
        assert!(is_library_folder("jQuery.ui-1.10"));
        assert!(!is_library_folder("content"));
        assert!(!is_library_folder("H5P.TrueFalse-1"));
        assert!(!is_library_folder("Other.Lib-1.0"));
        assert!(is_safe_part("library.json"));
        assert!(!is_safe_part(".."));
        assert!(!is_safe_part("a/b"));
        assert!(is_allowed_asset_ext("scripts/truefalse.JS"));
        assert!(!is_allowed_asset_ext("scripts/evil.sh"));
    }

    #[test]
    fn build_rejects_mismatched_archive_digest() {
        let dir = tempfile::tempdir().unwrap();
        let mut archives = BTreeMap::new();
        for &(lib, _) in &PINNED_SOURCES {
            let mut cursor = Cursor::new(Vec::new());
            {
                let mut zw = ZipWriter::new(&mut cursor);
                let opts =
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
                zw.start_file("H5P.TrueFalse-1.8/library.json", opts)
                    .unwrap();
                std::io::Write::write_all(&mut zw, b"{}").unwrap();
                zw.finish().unwrap();
            }
            archives.insert(lib.to_owned(), cursor.into_inner());
        }
        let err = build_runtime_from_archives(dir.path(), &dir.path().join("out"), &archives, None)
            .unwrap_err();
        assert!(matches!(err, H5pBuildError::DigestMismatch(_)));
    }
}
