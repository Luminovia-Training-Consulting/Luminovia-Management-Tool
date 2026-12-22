//! Verify and privately materialize the authenticated gzip/tar file stream.
//! Original owner/mode/link metadata is checked against the encrypted catalog;
//! desktop permissions remain private and archived symlinks are never created.
use flate2::read::MultiGzDecoder;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

const CHUNK: usize = 1024 * 1024;
const MAX_ITEMS: usize = 250_000;
const MAX_PATH: usize = 4096;
const MAX_XATTRS: usize = 1024 * 1024;

fn invalid() -> io::Error {
    io::Error::other("Recovered archive inventory or content is invalid")
}

fn safe_name(value: &str, allow_trailing_slash: bool) -> io::Result<(String, PathBuf)> {
    if value.is_empty() || value.len() > MAX_PATH || value.contains('\0') || value.starts_with('/')
    {
        return Err(invalid());
    }
    let canonical = if allow_trailing_slash {
        value.trim_end_matches('/')
    } else {
        value
    };
    if canonical.is_empty() {
        return Err(invalid());
    }
    let mut path = PathBuf::new();
    let mut normalized = Vec::new();
    for component in Path::new(canonical).components() {
        match component {
            Component::Normal(part) => {
                let part = part.to_str().ok_or_else(invalid)?;
                if part.is_empty() || part == "." || part == ".." || part.contains('/') {
                    return Err(invalid());
                }
                normalized.push(part);
                path.push(part);
            }
            _ => return Err(invalid()),
        }
    }
    if normalized.join("/") != canonical {
        return Err(invalid());
    }
    Ok((canonical.to_owned(), path))
}

fn number(item: &Value, key: &str) -> io::Result<u64> {
    item.get(key).and_then(Value::as_u64).ok_or_else(invalid)
}

fn private_dir(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_dir() || meta.file_type().is_symlink() || meta.permissions().readonly() {
                return Err(invalid());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let owner = rustix::process::geteuid().as_raw();
                if meta.uid() != owner || meta.mode() & 0o077 != 0 {
                    return Err(invalid());
                }
            }
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                let mut builder = fs::DirBuilder::new();
                builder.mode(0o700).create(path)?;
            }
            #[cfg(not(unix))]
            fs::create_dir(path)?;
            private_dir(path)
        }
        Err(e) => Err(e),
    }
}

fn private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    options.open(path)
}

fn member_kind(entry: &tar::Entry<'_, impl Read>) -> io::Result<&'static str> {
    let kind = entry.header().entry_type();
    if kind.is_file() {
        Ok("file")
    } else if kind.is_dir() {
        Ok("directory")
    } else if kind.is_hard_link() {
        Ok("hardlink")
    } else if kind.is_symlink() {
        Ok("symlink")
    } else {
        Err(invalid())
    }
}

#[derive(Default)]
struct Pax {
    attrs: Value,
    uid: Option<u64>,
    gid: Option<u64>,
    overrides: HashSet<String>,
}

fn read_pax(entry: &mut tar::Entry<'_, impl Read>) -> io::Result<Pax> {
    let mut pax = Pax {
        attrs: json!({}),
        ..Pax::default()
    };
    if let Some(extensions) = entry.pax_extensions()? {
        for extension in extensions {
            let extension = extension.map_err(|_| invalid())?;
            let key = extension.key().map_err(|_| invalid())?;
            let value = extension.value().map_err(|_| invalid())?;
            if !pax.overrides.insert(key.to_owned()) {
                return Err(invalid());
            }
            match key {
                "LUMINOVIA.xattrs" => {
                    pax.attrs = serde_json::from_str(value).map_err(|_| invalid())?
                }
                "uid" => pax.uid = Some(value.parse().map_err(|_| invalid())?),
                "gid" => pax.gid = Some(value.parse().map_err(|_| invalid())?),
                // These are understood by the tar reader and verified through
                // the effective path/link/size. Sparse and xattr transforms
                // from other producers are deliberately not accepted.
                "path" | "linkpath" | "size" | "mtime" | "atime" | "ctime" | "uname" | "gname"
                | "comment" | "charset" => {}
                _ => return Err(invalid()),
            }
        }
    }
    Ok(pax)
}

fn inventory(items: &[Value]) -> io::Result<HashMap<String, &Value>> {
    let mut result = HashMap::with_capacity(items.len());
    for item in items {
        let path = item
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        let (path, _) = safe_name(path, false)?;
        let kind = item
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if !matches!(kind, "file" | "directory" | "hardlink" | "symlink")
            || item.get("xattrs").and_then(Value::as_object).is_none()
            || item.get("link").and_then(Value::as_str).is_none()
            || number(item, "mode")? > 0o7777
        {
            return Err(invalid());
        }
        number(item, "uid")?;
        number(item, "gid")?;
        number(item, "bytes")?;
        if serde_json::to_vec(&item["xattrs"])
            .map_err(|_| invalid())?
            .len()
            > MAX_XATTRS
        {
            return Err(invalid());
        }
        if kind == "file" {
            let hash = item
                .get("sha256")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            if hash.len() != 64
                || !hash
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err(invalid());
            }
        }
        if result.insert(path, item).is_some() {
            return Err(invalid());
        }
    }
    if result.len() > MAX_ITEMS {
        return Err(invalid());
    }
    Ok(result)
}

const METADATA_WINDOW: u64 = 4 << 20;
struct Window<'a, R> {
    source: R,
    remaining: &'a std::cell::Cell<u64>,
}
impl<R: Read> Read for Window<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.remaining.get();
        if left == 0 && !buf.is_empty() {
            return Err(invalid());
        }
        let length = left.min(buf.len() as u64) as usize;
        let n = self.source.read(&mut buf[..length])?;
        self.remaining.set(left - n as u64);
        Ok(n)
    }
}

/// Extract and verify the full gzip/tar stream against the authenticated file
/// inventory. Symlinks are verified but intentionally not materialized.
pub(super) fn extract(reader: impl Read, filesystem: &Path, items: &[Value]) -> io::Result<Value> {
    private_dir(filesystem)?;
    let inventory = inventory(items)?;
    let mut maximum = 1024 * 1024u64;
    for (path, item) in &inventory {
        let payload = if item["type"] == "file" {
            number(item, "bytes")?
        } else {
            0
        };
        let overhead = 8192u64
            .checked_add(path.len() as u64)
            .and_then(|n| n.checked_add(serde_json::to_vec(&item["xattrs"]).ok()?.len() as u64))
            .ok_or_else(invalid)?;
        maximum = maximum
            .checked_add(payload)
            .and_then(|n| n.checked_add(overhead))
            .ok_or_else(invalid)?;
    }
    let decoder = MultiGzDecoder::new(reader).take(maximum.checked_add(1).ok_or_else(invalid)?);
    // Bound tar's automatic PAX and long-name allocations independently
    // of the size of the largest file in the catalog.
    let remaining = std::cell::Cell::new(METADATA_WINDOW);
    let mut archive = tar::Archive::new(Window {
        source: decoder,
        remaining: &remaining,
    });
    let mut seen = HashSet::with_capacity(inventory.len());
    let mut verified_files = HashSet::new();
    let mut links = 0usize;
    let mut regular_files = 0usize;
    let mut restored_bytes = 0u64;
    {
        let entries = archive.entries().map_err(|_| invalid())?;
        for entry in entries {
            let mut entry = entry.map_err(|_| invalid())?;
            let raw_path = entry.path_bytes();
            let raw_path = std::str::from_utf8(&raw_path).map_err(|_| invalid())?;
            let (path, relative) = safe_name(raw_path, true)?;
            if !seen.insert(path.clone()) {
                return Err(invalid());
            }
            let item = *inventory.get(&path).ok_or_else(invalid)?;
            let pax = read_pax(&mut entry)?;
            let kind = member_kind(&entry)?;
            let mode = entry.header().mode().map_err(|_| invalid())? as u64;
            let uid = pax
                .uid
                .unwrap_or(entry.header().uid().map_err(|_| invalid())?);
            let gid = pax
                .gid
                .unwrap_or(entry.header().gid().map_err(|_| invalid())?);
            let size = entry.size();
            let link = entry
                .link_name_bytes()
                .map(|value| {
                    std::str::from_utf8(&value)
                        .map(str::to_owned)
                        .map_err(|_| invalid())
                })
                .transpose()?
                .unwrap_or_default();
            if kind != item["type"].as_str().ok_or_else(invalid)?
                || mode != number(item, "mode")?
                || uid != number(item, "uid")?
                || gid != number(item, "gid")?
                || size != number(item, "bytes")?
                || link != item["link"].as_str().ok_or_else(invalid)?
                || pax.attrs != item["xattrs"]
            {
                return Err(invalid());
            }
            remaining.set(
                METADATA_WINDOW
                    .checked_add(entry.size())
                    .ok_or_else(invalid)?,
            );
            let destination = filesystem.join(&relative);
            let parent = destination.parent().ok_or_else(invalid)?;
            ensure_private_parents(filesystem, parent)?;
            match kind {
                "file" => {
                    let mut output = private_file(&destination)?;
                    let mut digest = Sha256::new();
                    let mut bytes = 0u64;
                    let mut buffer = vec![0u8; CHUNK];
                    loop {
                        let read = entry.read(&mut buffer).map_err(|_| invalid())?;
                        if read == 0 {
                            break;
                        }
                        bytes = bytes.checked_add(read as u64).ok_or_else(invalid)?;
                        if bytes > size {
                            return Err(invalid());
                        }
                        output.write_all(&buffer[..read]).map_err(|_| invalid())?;
                        digest.update(&buffer[..read]);
                    }
                    if bytes != size
                        || migration_history::hex_lower(&digest.finalize())
                            != item["sha256"].as_str().ok_or_else(invalid)?
                    {
                        return Err(invalid());
                    }
                    verified_files.insert(path);
                    regular_files += 1;
                    restored_bytes = restored_bytes.checked_add(bytes).ok_or_else(invalid)?;
                }
                "directory" => private_dir(&destination)?,
                "hardlink" => {
                    let (target_name, target_relative) = safe_name(&link, false)?;
                    if !verified_files.contains(&target_name) {
                        return Err(invalid());
                    }
                    let source = filesystem.join(target_relative);
                    let mut input =
                        crate::private_file::open_private(&source).map_err(|_| invalid())?;
                    let mut output = private_file(&destination)?;
                    let target_item = inventory.get(&target_name).ok_or_else(invalid)?;
                    let mut hash = Sha256::new();
                    let mut copied = 0u64;
                    let mut buffer = vec![0u8; CHUNK];
                    loop {
                        let count = input.read(&mut buffer).map_err(|_| invalid())?;
                        if count == 0 {
                            break;
                        }
                        copied = copied.checked_add(count as u64).ok_or_else(invalid)?;
                        output.write_all(&buffer[..count]).map_err(|_| invalid())?;
                        hash.update(&buffer[..count]);
                    }
                    if copied != number(target_item, "bytes")?
                        || migration_history::hex_lower(&hash.finalize())
                            != target_item["sha256"].as_str().ok_or_else(invalid)?
                    {
                        return Err(invalid());
                    }
                    verified_files.insert(path);
                    links += 1;
                }
                "symlink" => links += 1,
                _ => return Err(invalid()),
            }
        }
    }
    if seen.len() != inventory.len() {
        return Err(invalid());
    }

    let mut decoder = archive.into_inner().source;
    let mut trailing = [0u8; CHUNK];
    loop {
        let count = decoder.read(&mut trailing).map_err(|_| invalid())?;
        if count == 0 {
            break;
        }
        if trailing[..count].iter().any(|byte| *byte != 0) {
            return Err(invalid());
        }
    }
    if decoder.limit() == 0 {
        return Err(invalid());
    }
    Ok(json!({
        "status": "passed",
        "regularFiles": regular_files,
        "bytes": restored_bytes,
        "linksVerified": links,
        "archiveModesOwnersGroupsExact": true,
        "xattrsAndAclsCapturedInEncryptedCatalog": true,
        "desktopExtractionPermissions": "Private0700 directories/0600 regular files; original ownership/ACL/link metadata verified but privileged host permissions and absolute symlinks are not applied on this desktop."
    }))
}

fn ensure_private_parents(root: &Path, parent: &Path) -> io::Result<()> {
    let relative = parent.strip_prefix(root).map_err(|_| invalid())?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(invalid());
        };
        current.push(name);
        private_dir(&current)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::{io::Cursor, os::unix::fs::DirBuilderExt};

    fn add_xattrs(builder: &mut tar::Builder<GzEncoder<Vec<u8>>>) -> io::Result<()> {
        builder.append_pax_extensions([("LUMINOVIA.xattrs", br#"{"user.test":"AQ=="}"#.as_slice())])
    }

    #[test]
    fn verifies_pax_xattrs_and_copies_only_a_previously_verified_hardlink() {
        let encoder = GzEncoder::new(Vec::new(), Compression::fast());
        let mut builder = tar::Builder::new(encoder);
        add_xattrs(&mut builder).unwrap();
        let mut file = tar::Header::new_gnu();
        file.set_entry_type(tar::EntryType::Regular);
        file.set_mode(0o644);
        file.set_uid(0);
        file.set_gid(0);
        file.set_size(3);
        file.set_cksum();
        builder
            .append_data(&mut file, "a.txt", &b"abc"[..])
            .unwrap();

        add_xattrs(&mut builder).unwrap();
        let mut link = tar::Header::new_gnu();
        link.set_entry_type(tar::EntryType::Link);
        link.set_mode(0o644);
        link.set_uid(0);
        link.set_gid(0);
        link.set_size(0);
        link.set_link_name("a.txt").unwrap();
        link.set_cksum();
        builder.append_data(&mut link, "b.txt", &b""[..]).unwrap();
        let encoder = builder.into_inner().unwrap();
        let gzip = encoder.finish().unwrap();

        let xattrs = json!({"user.test":"AQ=="});
        let items = vec![
            json!({
                "path":"a.txt", "mode":0o644, "uid":0, "gid":0,
                "type":"file", "bytes":3, "link":"",
                "sha256": migration_history::sha256(b"abc"), "xattrs":xattrs
            }),
            json!({
                "path":"b.txt", "mode":0o644, "uid":0, "gid":0,
                "type":"hardlink", "bytes":0, "link":"a.txt", "xattrs":xattrs
            }),
        ];
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("filesystem");
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let report = extract(Cursor::new(gzip), &root, &items).unwrap();
        assert_eq!(fs::read(root.join("a.txt")).unwrap(), b"abc");
        assert_eq!(fs::read(root.join("b.txt")).unwrap(), b"abc");
        assert_eq!(report["regularFiles"], 1);
        assert_eq!(report["bytes"], 3);
        assert_eq!(report["linksVerified"], 1);
    }

    #[test]
    fn rejects_missing_or_unexpected_members_and_invalid_paths() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("filesystem");
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        assert!(safe_name("../escape", false).is_err());
        assert!(safe_name("/absolute", false).is_err());
        assert!(extract(Cursor::new(Vec::<u8>::new()), &root, &[]).is_err());
    }
}
