use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub(super) struct Worker {
    path: PathBuf,
    source: String,
}

/// Read Workbox's private source maps into the trace, but defer map deletion and
/// worker rewriting until the rest of the SBOM has validated successfully.
pub(super) fn collect(
    dist: &Path,
    trace: &mut BTreeMap<String, Vec<String>>,
) -> Result<Vec<Worker>, String> {
    let entries = fs::read_dir(dist).map_err(|_| "academy_sbom_workbox".to_owned())?;
    let mut names = entries
        .map(|entry| entry.map_err(|_| "academy_sbom_workbox".to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    names.sort_by_key(|entry| entry.file_name());
    let worker_names = names
        .into_iter()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let valid = name == "sw.js"
                || name
                    .strip_prefix("workbox-")
                    .and_then(|tail| tail.strip_suffix(".js"))
                    .is_some_and(|hash| {
                        hash.len() == 8
                            && hash
                                .bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    });
            valid.then_some(name)
        })
        .collect::<Vec<_>>();
    if !worker_names.iter().any(|name| name.starts_with("workbox-")) {
        return Err("The browser delivery is missing its generated Workbox runtime.".into());
    }
    let mut workers = Vec::new();
    for name in worker_names {
        let path = dist.join(&name);
        let map_path = dist.join(format!("{name}.map"));
        let metadata = fs::symlink_metadata(&map_path)
            .map_err(|_| "The private Workbox module inventory is missing.".to_owned())?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err("The private Workbox module inventory is missing.".into());
        }
        #[derive(serde::Deserialize)]
        struct SourceMap {
            sources: Vec<String>,
        }
        let map: SourceMap = serde_json::from_str(&super::sbom_build::read_text(&map_path)?)
            .map_err(|_| "Invalid Workbox source map.")?;
        trace.insert(name, map.sources);
        let source = super::sbom_build::read_text(&path)?;
        let source = strip_map_reference(&source).to_owned();
        workers.push(Worker { path, source });
    }
    Ok(workers)
}

fn strip_map_reference(source: &str) -> &str {
    let Some(start) = source.rfind("\n//# sourceMappingURL=") else {
        return source;
    };
    let tail = &source[start + 1..];
    if tail.trim_end().contains('\n') {
        return source;
    }
    &source[..start + 1]
}

/// Publish validated worker files and remove their private maps without
/// following destination symlinks.
pub(super) fn finish(workers: Vec<Worker>) -> Result<(), String> {
    for worker in workers {
        let parent = worker
            .path
            .parent()
            .ok_or_else(|| "academy_sbom_workbox".to_owned())?;
        let metadata =
            fs::symlink_metadata(&worker.path).map_err(|_| "academy_sbom_workbox".to_owned())?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err("academy_sbom_workbox".into());
        }
        let temp = super::sbom_build::stage(parent, &worker.source)?;
        temp.persist(&worker.path)
            .map_err(|_| "Cannot publish Academy worker.")?;
        let map_path = worker.path.with_extension("js.map");
        let map_meta =
            fs::symlink_metadata(&map_path).map_err(|_| "academy_sbom_workbox".to_owned())?;
        if !map_meta.is_file() || map_meta.file_type().is_symlink() {
            return Err("academy_sbom_workbox".into());
        }
        fs::remove_file(map_path).map_err(|_| "academy_sbom_workbox".to_owned())?;
    }
    Ok(())
}
