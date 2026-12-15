use serde_json::Value;
use std::path::{Component, Path};

const MISSING_NOTICE: &str = include_str!("templates/react-remove-scroll-bar-2.3.8.txt");
const UPSTREAM: &str = "https://github.com/theKashey/react-remove-scroll-bar/blob/7301c160fda44cb8cf2b9fdfde61efad35736196/LICENSE";

pub(super) fn load(
    modules: &Path,
    lock: &Value,
    path: String,
    files: Vec<String>,
) -> Result<super::sbom_components::Package, String> {
    if path.is_empty()
        || Path::new(&path).is_absolute()
        || Path::new(&path)
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err("unsafe Academy dependency path".into());
    }
    let directory = modules.join(&path);
    let resolved_directory = std::fs::canonicalize(&directory)
        .map_err(|_| "cannot resolve Academy dependency directory".to_owned())?;
    if !resolved_directory.starts_with(modules) {
        return Err("unsafe Academy dependency path".into());
    }
    let metadata_path = resolved_directory.join("package.json");
    let metadata: Value = serde_json::from_str(&super::sbom_build::read_text(&metadata_path)?)
        .map_err(|_| "invalid Academy dependency metadata".to_owned())?;
    let name = metadata
        .get("name")
        .and_then(Value::as_str)
        .ok_or("invalid Academy dependency metadata")?
        .to_owned();
    let version = metadata
        .get("version")
        .and_then(Value::as_str)
        .ok_or("invalid Academy dependency metadata")?
        .to_owned();
    let locked = lock["packages"].get(format!("node_modules/{path}"));
    let locked_version = locked
        .and_then(|v| v.get("version"))
        .and_then(Value::as_str);
    let licence = metadata
        .get("license")
        .and_then(Value::as_str)
        .or_else(|| {
            locked
                .and_then(|v| v.get("license"))
                .and_then(Value::as_str)
        })
        .ok_or_else(|| format!("Unreviewed browser dependency metadata: {path}"))?
        .to_owned();
    if name.is_empty()
        || licence.trim().is_empty()
        || version.is_empty()
        || locked_version != Some(version.as_str())
    {
        return Err(format!("Unreviewed browser dependency metadata: {path}"));
    }

    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&resolved_directory)
        .map_err(|_| "cannot list Academy dependency files".to_owned())?
    {
        let entry = entry.map_err(|_| "cannot list Academy dependency files".to_owned())?;
        let kind = entry
            .file_type()
            .map_err(|_| "cannot inspect Academy dependency file".to_owned())?;
        if kind.is_file() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if notice_name(&file) {
                entries.push(file);
            }
        }
    }
    entries.sort();
    let mut notices = Vec::new();
    if entries.is_empty() {
        if name != "react-remove-scroll-bar" || version != "2.3.8" || licence != "MIT" {
            return Err(format!("Missing browser dependency licence text: {path}"));
        }
        notices.push(format!(
            "### {name} {version} — {licence} — upstream LICENSE\n\n{UPSTREAM}\n\n{}",
            MISSING_NOTICE.trim()
        ));
    }
    for file in entries {
        let body = super::sbom_build::read_text(&resolved_directory.join(&file))?;
        notices.push(format!(
            "### {name} {version} — {licence} — {file}\n\n{}",
            body.trim()
        ));
    }

    Ok(super::sbom_components::Package {
        path,
        name,
        version,
        licence,
        files,
        notices,
    })
}

fn notice_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".license.txt") {
        return true;
    }
    let stem = lower.as_str();
    ["license", "licence", "copying", "notice", "copyright"]
        .iter()
        .any(|prefix| {
            if stem == *prefix {
                return true;
            }
            stem.strip_prefix(prefix).is_some_and(|tail| {
                tail.len() > 1
                    && matches!(tail.as_bytes().first(), Some(b'.' | b'_' | b'-'))
                    && tail[1..].bytes().all(|b| {
                        b.is_ascii_lowercase()
                            || b.is_ascii_digit()
                            || matches!(b, b'.' | b'_' | b'-')
                    })
            })
        })
}
