//! Git archive extraction and exact Git blob verification for `security-source-scan`.
//! Streams `git archive --format=tar` through `luminovia_backend::tar_read` without spawning `tar`.

use super::{CiError, is_sha40};
use luminovia_backend::hex::encode_lower;
use luminovia_backend::tar_read::{
    PaxOverrides, TAR_BLOCK_SIZE, parse_c_str, parse_octal_field, parse_pax_records,
    read_exact_or_eof, skip_exact, verify_header_checksum,
};
use sha1::{Digest, Sha1};
use std::fs::{self, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;

const GIT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_GIT_OUTPUT: usize = 16 * 1024 * 1024;
const MAX_ARCHIVE_FILE_BYTES: u64 = 128 * 1024 * 1024;

pub async fn git_bytes(repo_root: &Path, args: &[&str]) -> Result<Vec<u8>, CiError> {
    let fut = Command::new("git")
        .args(args)
        .current_dir(repo_root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();
    let output = timeout(GIT_TIMEOUT, fut)
        .await
        .map_err(|_| CiError::Git("Git command timed out.".to_owned()))?
        .map_err(|e| CiError::Git(format!("Git command failed: {e}")))?;
    if !output.status.success() || output.stdout.len() > MAX_GIT_OUTPUT {
        return Err(CiError::Git("Git command failed.".to_owned()));
    }
    Ok(output.stdout)
}

pub async fn git_text(repo_root: &Path, args: &[&str]) -> Result<String, CiError> {
    let bytes = git_bytes(repo_root, args).await?;
    String::from_utf8(bytes).map_err(|_| CiError::Git("Git output was not valid UTF-8.".to_owned()))
}

/// Extract a committed Git revision via `git archive --format=tar` using `tar_read` primitives.
pub async fn extract_git_archive(
    repo_root: &Path,
    revision: &str,
    destination: &Path,
) -> Result<(), CiError> {
    let repo = repo_root.to_path_buf();
    let rev = revision.to_owned();
    let dest = destination.to_path_buf();

    let handle = tokio::task::spawn_blocking(move || extract_git_archive_sync(&repo, &rev, &dest));
    timeout(GIT_TIMEOUT, handle)
        .await
        .map_err(|_| CiError::Git("Could not archive the selected Git revision.".to_owned()))?
        .map_err(|_| CiError::Git("Could not extract the selected Git revision.".to_owned()))?
}

fn extract_git_archive_sync(
    repo_root: &Path,
    revision: &str,
    destination: &Path,
) -> Result<(), CiError> {
    let mut child = std::process::Command::new("git")
        .args([
            "-c",
            "core.autocrlf=false",
            "archive",
            "--format=tar",
            revision,
        ])
        .current_dir(repo_root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| CiError::Git("Could not archive the selected Git revision.".to_owned()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| CiError::Git("Could not archive the selected Git revision.".to_owned()))?;
    let mut reader = BufReader::new(stdout);
    let unpack_res = unpack_git_tar_stream(&mut reader, destination);
    if unpack_res.is_err() {
        let _ = child.kill();
    }
    let status = child
        .wait()
        .map_err(|_| CiError::Git("Could not archive the selected Git revision.".to_owned()))?;
    unpack_res?;
    if !status.success() {
        return Err(CiError::Git(
            "Could not archive the selected Git revision.".to_owned(),
        ));
    }
    Ok(())
}

fn sanitize_tar_rel_path(raw: &str, is_dir: bool) -> Result<String, CiError> {
    let trimmed = if is_dir {
        raw.trim_end_matches('/')
    } else {
        raw
    };
    let clean = trimmed.strip_prefix("./").unwrap_or(trimmed);
    if clean.is_empty()
        || clean.starts_with('/')
        || clean.bytes().any(|b| matches!(b, b'\\' | 0))
        || clean.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(CiError::Git("Unsafe archive member path.".to_owned()));
    }
    Ok(clean.to_owned())
}

fn safe_dest_path(root: &Path, rel: &str, is_dir: bool) -> Result<PathBuf, CiError> {
    let mut current = root.to_path_buf();
    let parts: Vec<&str> = rel.split('/').collect();
    for (idx, part) in parts.iter().enumerate() {
        current.push(part);
        let create_dir = is_dir || idx + 1 < parts.len();
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || (create_dir && !meta.is_dir()) {
                    return Err(CiError::Git(
                        "Symlink or conflicting file inside extracted source.".to_owned(),
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if create_dir {
                    fs::create_dir(&current)
                        .map_err(|err| CiError::Io(format!("Failed to create dir: {err}")))?;
                }
            }
            Err(e) => {
                return Err(CiError::Io(format!(
                    "Failed to inspect extracted path: {e}"
                )));
            }
        }
    }
    Ok(current)
}

fn unpack_git_tar_stream(reader: &mut impl Read, destination: &Path) -> Result<(), CiError> {
    let mut pending_pax: Option<PaxOverrides> = None;
    let mut block = [0u8; TAR_BLOCK_SIZE];
    loop {
        let has_block = read_exact_or_eof(reader, &mut block).map_err(|e| {
            CiError::Git(format!("Could not extract the selected Git revision: {e}"))
        })?;
        if !has_block {
            if pending_pax.is_some() {
                return Err(CiError::Git("Orphan PAX header in git archive.".to_owned()));
            }
            break;
        }
        if block.iter().all(|&b| b == 0) {
            if pending_pax.is_some() {
                return Err(CiError::Git("Orphan PAX header before EOF.".to_owned()));
            }
            while read_exact_or_eof(reader, &mut block)
                .map_err(|e| CiError::Git(format!("Archive tail read error: {e}")))?
            {
                if !block.iter().all(|&b| b == 0) {
                    return Err(CiError::Git(
                        "Unexpected data after tar end-of-archive.".to_owned(),
                    ));
                }
            }
            break;
        }
        verify_header_checksum(&block)
            .map_err(|e| CiError::Git(format!("Invalid tar header: {e}")))?;

        let typeflag = block[156];
        let mode = parse_octal_field(&block[100..108], true)
            .map_err(|e| CiError::Git(format!("Invalid tar mode: {e}")))? as u32;
        let header_size = parse_octal_field(&block[124..136], true)
            .map_err(|e| CiError::Git(format!("Invalid tar size: {e}")))?;

        if matches!(typeflag, b'x' | b'g') {
            let is_global = typeflag == b'g';
            if !is_global && pending_pax.is_some() {
                return Err(CiError::Git("Consecutive PAX headers.".to_owned()));
            }
            if header_size > 1024 * 1024 {
                return Err(CiError::Git("Oversized PAX header.".to_owned()));
            }
            let mut pax_buf = vec![0u8; header_size as usize];
            if !read_exact_or_eof(reader, &mut pax_buf)
                .map_err(|e| CiError::Git(format!("Truncated PAX header: {e}")))?
            {
                return Err(CiError::Git("Truncated PAX header.".to_owned()));
            }
            let pad = (TAR_BLOCK_SIZE as u64 - (header_size % TAR_BLOCK_SIZE as u64))
                % TAR_BLOCK_SIZE as u64;
            skip_exact(reader, pad)
                .map_err(|e| CiError::Git(format!("PAX padding read failed: {e}")))?;
            let parsed = parse_pax_records(&pax_buf, is_global)
                .map_err(|e| CiError::Git(format!("Invalid PAX record: {e}")))?;
            if !is_global {
                pending_pax = Some(parsed);
            }
            continue;
        }

        if !matches!(typeflag, b'0' | 0 | b'5') {
            return Err(CiError::Git(
                "Unsupported archive entry type in tracked source.".to_owned(),
            ));
        }

        let pax = pending_pax.take().unwrap_or_default();
        let raw_name = match pax.path {
            Some(p) => p,
            None => {
                let short = parse_c_str(&block[0..100])
                    .map_err(|e| CiError::Git(format!("Invalid tar name: {e}")))?;
                let prefix = parse_c_str(&block[345..500])
                    .map_err(|e| CiError::Git(format!("Invalid tar prefix: {e}")))?;
                if prefix.is_empty() {
                    short.to_owned()
                } else {
                    format!("{prefix}/{short}")
                }
            }
        };
        let is_dir = typeflag == b'5';
        let size = pax.size.unwrap_or(header_size);
        if size > MAX_ARCHIVE_FILE_BYTES {
            return Err(CiError::Git("Archive member exceeds size cap.".to_owned()));
        }
        let rel = sanitize_tar_rel_path(&raw_name, is_dir)?;
        let target = safe_dest_path(destination, &rel, is_dir)?;

        if !is_dir {
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                let file_mode = if (mode & 0o111) != 0 { 0o755 } else { 0o644 };
                opts.mode(file_mode);
            }
            let _ = mode;
            let mut out = opts
                .open(&target)
                .map_err(|e| CiError::Io(format!("Failed to create extracted file: {e}")))?;
            let mut remaining = size;
            let mut buf = [0u8; 64 * 1024];
            while remaining > 0 {
                let want = (remaining.min(buf.len() as u64)) as usize;
                let n = reader
                    .read(&mut buf[..want])
                    .map_err(|e| CiError::Git(format!("Tar payload read error: {e}")))?;
                if n == 0 {
                    return Err(CiError::Git("Unexpected EOF in tar payload.".to_owned()));
                }
                out.write_all(&buf[..n])
                    .map_err(|e| CiError::Io(format!("Failed to write extracted file: {e}")))?;
                remaining -= n as u64;
            }
            let pad =
                (TAR_BLOCK_SIZE as u64 - (size % TAR_BLOCK_SIZE as u64)) % TAR_BLOCK_SIZE as u64;
            skip_exact(reader, pad)
                .map_err(|e| CiError::Git(format!("Tar padding read error: {e}")))?;
        } else if size != 0 {
            return Err(CiError::Git(
                "Directory tar entry has non-zero size.".to_owned(),
            ));
        }
    }
    Ok(())
}

/// Prove Git attributes did not omit or alter any file in the extracted snapshot.
pub async fn verify_snapshot(repo_root: &Path, target: &str, source: &Path) -> Result<(), CiError> {
    let raw_tree = git_bytes(repo_root, &["ls-tree", "-r", "-z", target]).await?;
    let tree_str = String::from_utf8(raw_tree).map_err(|_| {
        CiError::SecurityScan("Non-UTF-8 path in tracked source inventory".to_owned())
    })?;
    let entries: Vec<&str> = tree_str.split('\0').filter(|s| !s.is_empty()).collect();
    if entries.is_empty() {
        return Err(CiError::SecurityScan(
            "Empty tracked source inventory".to_owned(),
        ));
    }
    for entry in entries {
        let Some((meta_part, file)) = entry.split_once('\t') else {
            return Err(CiError::SecurityScan(
                "Unsupported entry in tracked source inventory".to_owned(),
            ));
        };
        let mut parts = meta_part.split(' ');
        let mode = parts.next();
        let kind = parts.next();
        let expected = parts.next();
        if parts.next().is_some()
            || !matches!(mode, Some("100644" | "100755"))
            || kind != Some("blob")
            || !expected.is_some_and(is_sha40)
        {
            return Err(CiError::SecurityScan(
                "Unsupported entry in tracked source inventory".to_owned(),
            ));
        }
        let expected = expected.unwrap_or("");
        let path = source.join(file);
        let lstat = fs::symlink_metadata(&path).map_err(|_| {
            CiError::SecurityScan("Tracked source must be a regular file".to_owned())
        })?;
        if lstat.file_type().is_symlink() || !lstat.is_file() {
            return Err(CiError::SecurityScan(
                "Tracked source must be a regular file".to_owned(),
            ));
        }
        let bytes = fs::read(&path)
            .map_err(|e| CiError::Io(format!("Unable to read extracted file: {e}")))?;
        let mut hasher = Sha1::new();
        hasher.update(format!("blob {}\0", bytes.len()).as_bytes());
        hasher.update(&bytes);
        let actual = encode_lower(hasher.finalize().as_slice());
        if actual != expected {
            return Err(CiError::SecurityScan(
                "Tracked source differs from its Git object".to_owned(),
            ));
        }
    }
    Ok(())
}
