//! Permit only reviewed Edge compatibility files. Native releases never
//! enumerate either tree, even when building from an older checkout.
use super::{checkout_dir as dir, invalid, release_paths};
use crate::runtime::retirement;
use serde_json::{Value, json};
use std::{collections::BTreeSet, io, path::Path};

const FUNCTIONS: &str = "supabase/functions";
const ROUTER: &str = "deploy/hostinger/selfhost/runtime";
const AVATAR: &str = "supabase/functions/files/avatar.ts";

fn excluded(name: &str) -> bool {
    matches!(
        name,
        "tests"
            | "test"
            | "__tests__"
            | "fixtures"
            | "node_modules"
            | ".git"
            | ".local"
            | "private"
    ) || name.ends_with("_test.ts")
        || name.rsplit_once(".test.").is_some_and(|(_, ext)| {
            matches!(
                ext,
                "js" | "jsx"
                    | "ts"
                    | "tsx"
                    | "mjs"
                    | "cjs"
                    | "mts"
                    | "cts"
                    | "mjsx"
                    | "cjsx"
                    | "mtsx"
                    | "ctsx"
            )
        })
}

fn collect(
    directory: &dir::Directory,
    prefix: &str,
    known: &BTreeSet<&str>,
    files: &mut BTreeSet<String>,
) -> io::Result<()> {
    dir::entries(directory, |name| {
        if prefix.starts_with(FUNCTIONS) && excluded(name) {
            return Ok(());
        }
        let path = format!("{prefix}/{name}");
        if !release_paths::allowed::<false>(&path) {
            return Err(io::Error::other("Unsafe release path"));
        }
        if path == "supabase/functions/course-documents/vendor-source.ts" {
            return Ok(());
        }
        if known.contains(path.as_str()) {
            if !dir::file(directory, name)?.metadata()?.is_file() || !files.insert(path) {
                return Err(invalid());
            }
            return Ok(());
        }
        let sub = format!("{path}/");
        if known
            .range(sub.as_str()..)
            .next()
            .is_some_and(|item| item.starts_with(&sub))
        {
            return collect(&dir::child(directory, name)?, &path, known, files);
        }
        Err(io::Error::other(
            "Edge input not tracked by the release inventory",
        ))
    })
}

pub(super) fn append(root: &Path, profile: &str, files: &mut Vec<Value>) -> io::Result<()> {
    if profile == "native" {
        return Ok(());
    }
    let known = retirement::packaged_inputs()
        .chain(retirement::historical_inputs().iter().copied())
        .collect();
    let mut found = BTreeSet::new();
    for tree in [FUNCTIONS, ROUTER] {
        collect(&dir::open_directory(root, tree)?, tree, &known, &mut found)?;
    }
    if profile == "mixed" {
        // Only the handler directory is mounted on older installations.
        found.remove(AVATAR);
        files.push(json!([AVATAR, "src/lib/canonical-png.ts", false]));
    }
    files.extend(found.into_iter().map(|name| json!([name, name, false])));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn native_needs_no_edge_checkout_and_legacy_packages_only_reviewed_handlers() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let mut files = vec![];
        append(&root, "native", &mut files).unwrap();
        assert!(files.is_empty());
        let functions = root.join(FUNCTIONS).join("files");
        fs::create_dir_all(&functions).unwrap();
        fs::create_dir_all(root.join(ROUTER)).unwrap();
        for file in ["index.ts", "handler_test.ts", "handler.test.mjs"] {
            fs::write(functions.join(file), "test").unwrap();
        }
        append(&root, "mixed", &mut files).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0][0], AVATAR);
        fs::write(root.join(AVATAR), "local compatibility export").unwrap();
        let mut mapped = vec![];
        append(&root, "mixed", &mut mapped).unwrap();
        assert_eq!(files, mapped);
        fs::remove_file(root.join(AVATAR)).unwrap();
        files.clear();
        append(&root, "storage-edge-native-delivery", &mut files).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0][0], "supabase/functions/files/index.ts");
        for extra in ["new.ts", ".env.local", "unreviewed.mjs"] {
            fs::write(functions.join(extra), "").unwrap();
            assert!(append(&root, "mixed", &mut files).is_err());
            assert_eq!(files.len(), 1);
            fs::remove_file(functions.join(extra)).unwrap();
        }
        #[cfg(unix)]
        {
            let index = functions.join("index.ts");
            fs::remove_file(&index).unwrap();
            std::os::unix::fs::symlink("handler_test.ts", index).unwrap();
            assert!(append(&root, "mixed", &mut files).is_err());
        }
    }
}
