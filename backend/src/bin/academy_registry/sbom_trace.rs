use std::collections::{BTreeMap, BTreeSet};

pub(super) fn packages(
    trace: BTreeMap<String, Vec<String>>,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut packages = BTreeMap::<String, BTreeSet<String>>::new();
    for (file, sources) in trace {
        if file.is_empty()
            || file.contains('\\')
            || file.starts_with('/')
            || file
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == "..")
        {
            return Err("Unsafe Academy dependency path.".into());
        }
        for source in sources {
            let parts: Vec<_> = source.split('/').collect();
            let Some(first) = parts.iter().position(|p| *p == "node_modules") else {
                continue;
            };
            let Some(last) = parts.iter().rposition(|p| *p == "node_modules") else {
                continue;
            };
            let Some(name) = parts.get(last + 1) else {
                continue;
            };
            let end = last + if name.starts_with('@') { 3 } else { 2 };
            if end > parts.len() {
                return Err("Unsafe Academy dependency path.".into());
            }
            let package: Vec<_> = parts[first + 1..end].to_vec();
            if package.iter().any(|p| {
                p.is_empty()
                    || *p == "."
                    || *p == ".."
                    || !p
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"@_.-".contains(&b))
            }) {
                return Err("Unsafe Academy dependency path.".into());
            }
            packages
                .entry(package.join("/"))
                .or_default()
                .insert(file.clone());
        }
    }
    if packages.is_empty() {
        return Err("No rendered browser dependencies were found.".into());
    }
    Ok(packages
        .into_iter()
        .map(|(p, files)| (p, files.into_iter().collect()))
        .collect())
}
