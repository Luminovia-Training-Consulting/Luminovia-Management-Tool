//! Filters and copies the sanitized source snapshot for isolated complete acceptance.
//! Nested secrets, runtime remnants and symlink aliases are excluded.
//!
//! Ported from `scripts/runtime-snapshot.mjs` and `scripts/runtime-snapshot.test.mjs`.

use super::{RuntimeError, RuntimeErrorKind};
use std::fs;
use std::path::{Component, Path, PathBuf};

const GENERATED_DIRECTORIES: &[&str] = &[
    ".git",
    ".local",
    ".nuxt",
    ".output",
    ".theme",
    "node_modules",
    "dist",
    "coverage",
    "test-results",
    "playwright-report",
    "target",
    "__pycache__",
];

fn normalize_components(path: &Path) -> Result<Vec<String>, ()> {
    let abs = std::path::absolute(path).map_err(|_| ())?;
    let mut parts = Vec::new();
    for comp in abs.components() {
        match comp {
            Component::Prefix(p) => parts.push(p.as_os_str().to_string_lossy().into_owned()),
            Component::RootDir => {}
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(seg) => {
                let s = seg.to_str().ok_or(())?;
                parts.push(s.to_owned());
            }
        }
    }
    Ok(parts)
}

fn relative_parts(source: &Path, source_root: &Path) -> Option<Vec<String>> {
    let root_parts = normalize_components(source_root).ok()?;
    let src_parts = normalize_components(source).ok()?;
    if src_parts.len() < root_parts.len() {
        return None;
    }
    let matches_prefix = root_parts.iter().zip(src_parts.iter()).all(|(a, b)| {
        #[cfg(windows)]
        {
            a.eq_ignore_ascii_case(b)
        }
        #[cfg(not(windows))]
        {
            a == b
        }
    });
    if !matches_prefix {
        return None;
    }
    Some(src_parts[root_parts.len()..].to_vec())
}

/// Returns `true` iff `source` is inside `source_root`, non-symlinked, and free of
/// private, generated, or credential files.
pub fn runtime_snapshot_source(source: &Path, source_root: &Path) -> bool {
    let Some(parts) = relative_parts(source, source_root) else {
        return false;
    };
    if parts.is_empty() {
        return true;
    }
    if parts.iter().any(|part| {
        GENERATED_DIRECTORIES.contains(&part.as_str())
            || (part.starts_with(".env") && part != ".env.example")
            || part.starts_with(".nuxt-")
            || part.ends_with(".tsbuildinfo")
            || part.ends_with(".pyc")
    }) {
        return false;
    }
    if parts.first().map(String::as_str) == Some("supabase")
        && parts
            .get(1)
            .is_some_and(|p| p == ".temp" || p == ".branches")
    {
        return false;
    }
    if parts.first().map(String::as_str) == Some("deploy")
        && parts.get(1).map(String::as_str) == Some("hostinger")
        && (parts[2..].iter().any(|p| p == "private" || p == "site")
            || parts.last().is_some_and(|p| p.ends_with(".env")))
    {
        return false;
    }
    fs::symlink_metadata(source).is_ok_and(|meta| !meta.file_type().is_symlink())
}

/// Recursively copies `source_root` to `dest_root`, keeping only entries admitted by
/// [`runtime_snapshot_source`].
pub fn copy_snapshot(source_root: &Path, dest_root: &Path) -> Result<(), RuntimeError> {
    if !runtime_snapshot_source(source_root, source_root) {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Io,
            "Invalid snapshot source root.",
        ));
    }
    copy_dir_filtered(source_root, dest_root, source_root)
}

fn copy_dir_filtered(
    src_dir: &Path,
    dst_dir: &Path,
    source_root: &Path,
) -> Result<(), RuntimeError> {
    fs::create_dir_all(dst_dir).map_err(|e| {
        RuntimeError::new(
            RuntimeErrorKind::Io,
            format!(
                "failed to create snapshot directory {}: {e}",
                dst_dir.display()
            ),
        )
    })?;
    let mut entries: Vec<PathBuf> = fs::read_dir(src_dir)
        .map_err(|e| {
            RuntimeError::new(
                RuntimeErrorKind::Io,
                format!("failed to read directory {}: {e}", src_dir.display()),
            )
        })?
        .filter_map(|res| res.ok().map(|e| e.path()))
        .collect();
    entries.sort();

    for path in entries {
        if !runtime_snapshot_source(&path, source_root) {
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let target = dst_dir.join(name);
        let meta = fs::symlink_metadata(&path).map_err(|e| {
            RuntimeError::new(
                RuntimeErrorKind::Io,
                format!("failed to stat {}: {e}", path.display()),
            )
        })?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            copy_dir_filtered(&path, &target, source_root)?;
        } else if meta.is_file() {
            fs::copy(&path, &target).map_err(|e| {
                RuntimeError::new(
                    RuntimeErrorKind::Io,
                    format!(
                        "failed to copy {} to {}: {e}",
                        path.display(),
                        target.display()
                    ),
                )
            })?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = meta.permissions().mode() & 0o777;
                let _ = fs::set_permissions(&target, fs::Permissions::from_mode(mode));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, rel: &str, value: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, value).unwrap();
    }

    fn collect_files(dir: &Path, base: &Path, out: &mut Vec<String>) {
        let mut entries: Vec<_> = fs::read_dir(dir).unwrap().map(|r| r.unwrap()).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let p = entry.path();
            if p.is_dir() {
                collect_files(&p, base, out);
            } else {
                let rel = p
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push(rel);
            }
        }
    }

    #[test]
    fn qa_copy_omits_nested_private_env_generated_state_and_retains_examples() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source");
        let output = tmp.path().join("snapshot");
        fs::create_dir_all(&source).unwrap();

        let private_value = "FICTIONAL_PRIVATE_VALUE_MUST_NOT_ENTER_QA";
        let mut retained = vec![
            "src/main.ts",
            "supabase/migrations/20261115120000_example.sql",
            ".env.example",
            "deploy/hostinger/.env.example",
            "deploy/hostinger/selfhost/.env.example",
            "deploy/hostinger/compose.yml",
        ];
        for name in &retained {
            put(
                &source,
                name,
                &format!("Fictional public source/template {name}"),
            );
        }
        for excluded in [
            ".env.local",
            "src/nested/.env.production",
            "deploy/hostinger/.env",
            "deploy/hostinger/private/credentials.txt",
            "deploy/hostinger/selfhost/private/selfhost.env",
            "deploy/hostinger/site/index.html",
            "deploy/hostinger/selfhost/selfhost.env",
            "src/nested/.local/state.txt",
            "nested/node_modules/package/index.js",
            "nested/dist/bundle.js",
            "supabase/.temp/project-ref",
            "supabase/.branches/state",
            "nested/tsconfig.tsbuildinfo",
            "deploy/hostinger/updates/__pycache__/updater.pyc",
        ] {
            put(&source, excluded, private_value);
        }

        copy_snapshot(&source, &output).unwrap();
        let mut delivered = Vec::new();
        collect_files(&output, &output, &mut delivered);
        delivered.sort();
        retained.sort();
        assert_eq!(delivered, retained);
        for rel in delivered {
            let text = fs::read_to_string(output.join(rel)).unwrap();
            assert!(!text.contains(private_value));
        }
    }

    #[test]
    fn snapshot_rejects_paths_outside_source_root() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source");
        let outside = tmp.path().join("outside-private.env");
        fs::create_dir_all(&source).unwrap();
        fs::write(&outside, "FICTIONAL_OUTSIDE_PRIVATE_VALUE").unwrap();
        assert!(!runtime_snapshot_source(&outside, &source));
        assert!(!runtime_snapshot_source(
            &source.join("../outside-private.env"),
            &source
        ));
    }

    #[cfg(unix)]
    #[test]
    fn snapshot_rejects_symlink_aliases() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source");
        let output = tmp.path().join("snapshot");
        let outside = tmp.path().join("outside-private.env");
        fs::create_dir_all(&source).unwrap();
        fs::write(&outside, "FICTIONAL_OUTSIDE_PRIVATE_VALUE").unwrap();
        put(&source, "src/main.ts", "Fictional legitimate source");
        symlink(&outside, source.join("src/looks-public.ts")).unwrap();
        assert!(!runtime_snapshot_source(&outside, &source));
        copy_snapshot(&source, &output).unwrap();
        let mut delivered = Vec::new();
        collect_files(&output, &output, &mut delivered);
        assert_eq!(delivered, vec!["src/main.ts"]);
        assert!(
            !fs::read_to_string(output.join("src/main.ts"))
                .unwrap()
                .contains("FICTIONAL_OUTSIDE_PRIVATE_VALUE")
        );
    }
}
