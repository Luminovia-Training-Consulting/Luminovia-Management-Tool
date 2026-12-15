fn residual_present(source: &File, relative: &str) -> Result<bool> {
    if relative.is_empty() || relative.starts_with('/') || relative.contains('\\') {
        return Err("installation_evidence_unavailable");
    }
    let parts: Vec<_> = relative.split('/').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || *part == "." || *part == ".." || part.contains('\0'))
    {
        return Err("installation_evidence_unavailable");
    }

    let mut parent = source
        .try_clone()
        .map_err(|_| "installation_evidence_unavailable")?;
    for component in &parts[..parts.len() - 1] {
        let metadata = match entry_metadata(&parent, component) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err("installation_evidence_unavailable"),
        };
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err("installation_evidence_unavailable");
        }
        parent = match open_dir(&parent, component, "installation_release_missing") {
            Ok(directory) => directory,
            Err("installation_release_missing") => match entry_metadata(&parent, component) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                _ => return Err("installation_evidence_unavailable"),
            },
            Err(error) => return Err(error),
        };
    }

    let leaf = parts[parts.len() - 1];
    let metadata = match entry_metadata(&parent, leaf) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err("installation_evidence_unavailable"),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.nlink() != 1 {
        return Err("installation_evidence_unavailable");
    }
    Ok(true)
}
