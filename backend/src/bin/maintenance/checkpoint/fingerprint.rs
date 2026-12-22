//! Byte and metadata inventory for an approved recovery tree.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

const ROOT_ERROR: &str = "unsafe_recovery_directory";
const ABSOLUTE_LINK: &str = "recovery_absolute_symlink_requires_review";
const EXTERNAL_LINK: &str = "recovery_external_symlink_requires_review";
const LINK_CYCLE: &str = "recovery_symlink_cycle_requires_review";
const SPECIAL_FILE: &str = "recovery_special_file_requires_review";
const FINGERPRINT_ERROR: &str = "recovery_fingerprint_failed";
const SIZE_ERROR: &str = "recovery_size_estimate_failed";

#[derive(Serialize, Deserialize, Debug, Clone, Eq, PartialEq)]
pub(super) struct Fingerprint {
    pub(super) sha256: String,
    pub(super) bytes: u64,
    pub(super) entries: u64,
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

fn plain_directory(path: &Path, error: &'static str) -> Result<PathBuf, &'static str> {
    if is_symlink(path)
        || !fs::metadata(path).is_ok_and(|metadata| metadata.is_dir())
        || path.ancestors().any(is_symlink)
    {
        return Err(error);
    }
    fs::canonicalize(path).map_err(|_| error)
}

// Resolve link components without following a path outside the approved
// tree. Missing internal targets are permitted, absolute links are not.
fn ensure_link_is_inside(root: &Path, link: &Path) -> Result<(), &'static str> {
    let mut current = link.parent().ok_or(EXTERNAL_LINK)?.to_owned();
    let mut remaining = vec![link.file_name().ok_or(EXTERNAL_LINK)?.to_owned()];
    let mut hops = 0;
    while let Some(part) = remaining.pop() {
        if part == "." {
            continue;
        }
        if part == ".." {
            if current == root || !current.pop() {
                return Err(EXTERNAL_LINK);
            }
            continue;
        }
        let next = current.join(part);
        match fs::symlink_metadata(&next) {
            Ok(m) if m.is_symlink() => {
                hops += 1;
                if hops > 40 {
                    return Err(LINK_CYCLE);
                }
                let target = fs::read_link(&next).map_err(|_| FINGERPRINT_ERROR)?;
                if target.is_absolute() {
                    return Err(ABSOLUTE_LINK);
                }
                remaining.extend(target.components().rev().map(|c| c.as_os_str().to_owned()));
            }
            Ok(_) => current = next,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => current = next,
            Err(_) => return Err(FINGERPRINT_ERROR),
        }
    }
    Ok(())
}

fn python_string(value: &str) -> String {
    let mut result = String::with_capacity(value.len() + 2);
    result.push('"');
    for ch in value.chars() {
        match ch {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\u{0008}' => result.push_str("\\b"),
            '\u{0009}' => result.push_str("\\t"),
            '\u{000a}' => result.push_str("\\n"),
            '\u{000c}' => result.push_str("\\f"),
            '\u{000d}' => result.push_str("\\r"),
            ch if (ch as u32) < 0x20 || (ch as u32) >= 0x7f => {
                let code = ch as u32;
                if code <= 0xffff {
                    result.push_str(&format!("\\u{code:04x}"));
                } else {
                    let scalar = code - 0x10000;
                    let high = 0xd800 + (scalar >> 10);
                    let low = 0xdc00 + (scalar & 0x3ff);
                    result.push_str(&format!("\\u{high:04x}\\u{low:04x}"));
                }
            }
            ch => result.push(ch),
        }
    }
    result.push('"');
    result
}

fn relative_name(root: &Path, path: &Path) -> Result<String, &'static str> {
    let relative = path.strip_prefix(root).map_err(|_| FINGERPRINT_ERROR)?;
    if relative.as_os_str().is_empty() {
        return Ok(".".to_owned());
    }
    let mut name = String::new();
    for component in relative.components() {
        let Component::Normal(part) = component else {
            return Err(FINGERPRINT_ERROR);
        };
        if !name.is_empty() {
            name.push('/');
        }
        name.push_str(part.to_str().ok_or(FINGERPRINT_ERROR)?);
    }
    Ok(name)
}

fn metadata_fields(metadata: &fs::Metadata) -> (u32, u32, u32) {
    (metadata.mode() & 0o7777, metadata.uid(), metadata.gid())
}

fn base_record(name: &str, mode: u32, uid: u32, gid: u32) -> String {
    format!("[{},{mode},{uid},{gid}", python_string(name))
}

fn sha_file(path: &Path, expected: &fs::Metadata) -> Result<(u64, String), &'static str> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| FINGERPRINT_ERROR)?;
    if !file.metadata().map_err(|_| FINGERPRINT_ERROR)?.is_file() {
        return Err(SPECIAL_FILE);
    }
    let size = file.metadata().map_err(|_| FINGERPRINT_ERROR)?.len();
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|_| FINGERPRINT_ERROR)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    let after = file.metadata().map_err(|_| FINGERPRINT_ERROR)?;
    if expected.dev() != after.dev()
        || expected.ino() != after.ino()
        || expected.len() != after.len()
        || expected.ctime() != after.ctime()
        || expected.ctime_nsec() != after.ctime_nsec()
    {
        return Err(FINGERPRINT_ERROR);
    }
    Ok((size, luminovia_backend::hex::encode_lower(&hash.finalize())))
}

fn record_content(
    path: &Path,
    root: &Path,
    metadata: &fs::Metadata,
) -> Result<(String, u64), &'static str> {
    let name = relative_name(root, path)?;
    let (mode, uid, gid) = metadata_fields(metadata);
    if metadata.file_type().is_symlink() {
        ensure_link_is_inside(root, path)?;
        let target = fs::read_link(path).map_err(|_| FINGERPRINT_ERROR)?;
        let target = target.to_str().ok_or(FINGERPRINT_ERROR)?;
        Ok((
            format!(
                "{},\"link\",{}]",
                base_record(&name, mode, uid, gid),
                python_string(target)
            ),
            0,
        ))
    } else if metadata.is_dir() {
        Ok((
            format!("{},\"directory\"]", base_record(&name, mode, uid, gid)),
            0,
        ))
    } else if metadata.is_file() {
        let (size, sha256) = sha_file(path, metadata)?;
        Ok((
            format!(
                "{},\"file\",{size},{}]",
                base_record(&name, mode, uid, gid),
                python_string(&sha256)
            ),
            size,
        ))
    } else {
        Err(SPECIAL_FILE)
    }
}

pub(super) fn fingerprint(root: &Path) -> Result<Fingerprint, &'static str> {
    if plain_directory(root, ROOT_ERROR)? != root {
        return Err(ROOT_ERROR);
    }
    let mut pending = vec![root.to_path_buf()];
    let mut records: Vec<(String, String)> = Vec::new();
    let mut bytes = 0u64;
    while let Some(path) = pending.pop() {
        let metadata = fs::symlink_metadata(&path).map_err(|_| FINGERPRINT_ERROR)?;
        let name = relative_name(root, &path)?;
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            for entry in fs::read_dir(&path).map_err(|_| FINGERPRINT_ERROR)? {
                pending.push(entry.map_err(|_| FINGERPRINT_ERROR)?.path());
            }
        }
        let (record, size) = record_content(&path, root, &metadata)?;
        bytes = bytes.checked_add(size).ok_or(FINGERPRINT_ERROR)?;
        records.push((name, record));
    }
    records.sort_by(|left, right| left.0.cmp(&right.0));
    let mut encoded = Sha256::new();
    encoded.update(b"[");
    for (index, (_, record)) in records.iter().enumerate() {
        if index != 0 {
            encoded.update(b",");
        }
        encoded.update(record.as_bytes());
    }
    encoded.update(b"]");
    Ok(Fingerprint {
        sha256: luminovia_backend::hex::encode_lower(&encoded.finalize()),
        bytes,
        entries: records.len() as u64,
    })
}

pub(super) fn live_size(root: &Path) -> Result<u64, &'static str> {
    plain_directory(root, ROOT_ERROR)?;
    let mut pending = vec![root.to_path_buf()];
    let mut total = 0u64;
    while let Some(directory) = pending.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(SIZE_ERROR),
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return Err(SIZE_ERROR),
            };
            let path = entry.path();
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return Err(SIZE_ERROR),
            };
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                pending.push(path);
            } else if metadata.is_file() {
                total = total.checked_add(metadata.len()).ok_or(SIZE_ERROR)?;
            }
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    #[test]
    fn stable_metadata_and_unicode_encoding() {
        assert_eq!(python_string("ä😀"), r#""\u00e4\ud83d\ude00""#);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (mode, uid, gid) = metadata_fields(&fs::metadata(root).unwrap());
        let record = format!(r#"[[".",{mode},{uid},{gid},"directory"]]"#);
        assert_eq!(
            fingerprint(root).unwrap().sha256,
            luminovia_backend::hex::encode_lower(&Sha256::digest(record))
        );
        fs::write(root.join("ä"), b"abc").unwrap();
        let first = fingerprint(root).unwrap();
        assert_eq!((first.entries, first.bytes), (2, 3));
        assert_eq!(live_size(root).unwrap(), 3);
        fs::write(root.join("ä"), b"cba").unwrap();
        assert_ne!(first, fingerprint(root).unwrap());
    }
    #[test]
    fn rejects_escape_via_missing_target_and_cycles() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        symlink("missing", root.join("ok")).unwrap();
        assert!(fingerprint(root).is_ok());
        symlink("ok/../../secret", root.join("bad")).unwrap();
        assert_eq!(fingerprint(root), Err(EXTERNAL_LINK));
        fs::remove_file(root.join("bad")).unwrap();
        symlink("cycle", root.join("cycle")).unwrap();
        assert_eq!(fingerprint(root), Err(LINK_CYCLE));
        fs::remove_file(root.join("cycle")).unwrap();
        symlink(root, root.join("absolute")).unwrap();
        assert_eq!(fingerprint(root), Err(ABSOLUTE_LINK));
    }
}
