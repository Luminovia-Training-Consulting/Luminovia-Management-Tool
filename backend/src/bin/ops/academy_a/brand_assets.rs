//! Academy brand loading, PNG metadata stripping, and Git archive extraction.

use super::AcademyError;
use crate::ops::local_ops::open_nofollow_readonly;
use flate2::Crc;
use luminovia_backend::identifiers::is_uuid_lower;
use luminovia_backend::tar_read::{
    PaxOverrides, TAR_BLOCK_SIZE, parse_c_str, parse_octal_field, parse_pax_records,
    read_exact_or_eof, skip_exact, verify_header_checksum,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

const MAX_CONFIG_BYTES: usize = 16_384;
const MAX_PNG_BYTES: usize = 2_097_152;
const MAX_ARCHIVE_STREAM_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct AcademyBrand {
    pub edition: String,
    pub installation_id: String,
    pub name: String,
    pub short_name: String,
    pub default_language: String,
    pub default_theme: String,
    pub theme_color: String,
}

/// Read a bounded regular non-symlink file into memory.
pub fn read_bounded_regular(path: &Path, max_bytes: usize) -> Result<Vec<u8>, AcademyError> {
    let mut file = open_nofollow_readonly(path)
        .map_err(|_| AcademyError::new("academy_brand_file", "invalid brand file size or type"))?;
    let meta = file
        .metadata()
        .map_err(|_| AcademyError::new("academy_brand_file", "invalid brand file size or type"))?;
    if !meta.is_file() || meta.len() < 1 || meta.len() > max_bytes as u64 {
        return Err(AcademyError::new(
            "academy_brand_file",
            "invalid brand file size or type",
        ));
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    file.read_to_end(&mut buf)
        .map_err(|_| AcademyError::new("academy_brand_file", "brand file changed while reading"))?;
    if buf.len() != meta.len() as usize {
        return Err(AcademyError::new(
            "academy_brand_file",
            "brand file changed while reading",
        ));
    }
    Ok(buf)
}

fn read_png_stripped(path: &Path, exact_size: Option<u32>) -> Result<Vec<u8>, AcademyError> {
    let err = |msg: &'static str| AcademyError::new("academy_brand_png", msg);
    let bytes = read_bounded_regular(path, MAX_PNG_BYTES)?;
    const SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.get(..8) != Some(SIG) {
        return Err(err("brand image is not PNG"));
    }
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(SIG);
    let mut offset = 8usize;
    let mut has_data = false;
    while offset + 12 <= bytes.len() {
        let size = u32::from_be_bytes(
            bytes[offset..offset + 4]
                .try_into()
                .map_err(|_| err("invalid brand image chunk"))?,
        ) as usize;
        let kind_bytes = &bytes[offset + 4..offset + 8];
        if !kind_bytes.iter().all(u8::is_ascii_alphabetic) {
            return Err(err("invalid brand image chunk"));
        }
        let kind = std::str::from_utf8(kind_bytes).map_err(|_| err("invalid brand image chunk"))?;
        let next = offset
            .checked_add(12)
            .and_then(|n| n.checked_add(size))
            .ok_or_else(|| err("invalid brand image chunk"))?;
        if next > bytes.len() {
            return Err(err("invalid brand image chunk"));
        }
        let mut crc = Crc::new();
        crc.update(&bytes[offset + 4..next - 4]);
        let stored_crc = u32::from_be_bytes(
            bytes[next - 4..next]
                .try_into()
                .map_err(|_| err("invalid brand image checksum"))?,
        );
        if crc.sum() != stored_crc {
            return Err(err("invalid brand image checksum"));
        }
        if offset == 8 {
            if kind != "IHDR" || size != 13 {
                return Err(err("brand image lacks a PNG header"));
            }
            let w = u32::from_be_bytes(
                bytes[offset + 8..offset + 12]
                    .try_into()
                    .map_err(|_| err("invalid brand image dimensions"))?,
            );
            let h = u32::from_be_bytes(
                bytes[offset + 12..offset + 16]
                    .try_into()
                    .map_err(|_| err("invalid brand image dimensions"))?,
            );
            if w < 1
                || h < 1
                || w > 2048
                || h > 1024
                || exact_size.is_some_and(|s| w != s || h != s)
            {
                return Err(err("invalid brand image dimensions"));
            }
        } else if kind == "IHDR" {
            return Err(err("invalid repeated brand image header"));
        }
        let keep = matches!(
            kind,
            "IHDR" | "PLTE" | "IDAT" | "IEND" | "tRNS" | "sRGB" | "gAMA" | "cHRM" | "pHYs"
        );
        if !keep && kind_bytes[0].is_ascii_uppercase() {
            return Err(err("unsupported critical brand image chunk"));
        }
        if keep {
            out.extend_from_slice(&bytes[offset..next]);
        }
        if kind == "IDAT" && size > 0 {
            has_data = true;
        }
        if kind == "IEND" {
            if !has_data || size != 0 || next != bytes.len() {
                return Err(err("invalid brand image end"));
            }
            return Ok(out);
        }
        offset = next;
    }
    Err(err("brand image is incomplete"))
}

fn valid_human_text(raw: &str, max_len: usize) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > max_len {
        return None;
    }
    if trimmed.chars().any(|c| {
        c.is_control()
            || matches!(c, '<' | '>' | '\u{00ad}' | '\u{061c}' | '\u{feff}')
            || ('\u{200b}'..='\u{200f}').contains(&c)
            || ('\u{202a}'..='\u{202e}').contains(&c)
            || ('\u{2060}'..='\u{206f}').contains(&c)
    }) {
        return None;
    }
    Some(trimmed.to_owned())
}

fn valid_png_name(s: &str) -> bool {
    let Some(stem) = s.strip_suffix(".png") else {
        return false;
    };
    (1..=72).contains(&stem.len())
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Load and validate a customer brand file and its adjacent PNG assets.
pub fn load_academy_brand(
    brand_file: Option<&Path>,
    public_root: &Path,
) -> Result<(AcademyBrand, BTreeMap<String, Vec<u8>>), AcademyError> {
    let reject = || {
        AcademyError::new(
            "academy_brand_invalid",
            "Invalid academy brand file or image assets. Check the documented format and dimensions.",
        )
    };
    let Some(file) = brand_file else {
        return Err(AcademyError::new(
            "academy_brand_internal",
            "Packaging requires an explicit customer edition.",
        ));
    };
    if !file.is_absolute() {
        return Err(AcademyError::new(
            "academy_brand_path",
            "PORTAL_ACADEMY_BRAND_FILE must be an absolute local filename.",
        ));
    }
    let raw = read_bounded_regular(file, MAX_CONFIG_BYTES).map_err(|_| reject())?;
    let val: Value = serde_json::from_slice(&raw).map_err(|_| reject())?;
    let obj = val.as_object().ok_or_else(reject)?;
    if obj.len() == 1 && obj.get("edition").and_then(Value::as_str) == Some("internal") {
        return Err(AcademyError::new(
            "academy_brand_internal",
            "Packaging requires an explicit customer edition.",
        ));
    }
    const EXPECTED_KEYS: &[&str] = &[
        "edition",
        "installationId",
        "name",
        "shortName",
        "defaultLanguage",
        "defaultTheme",
        "themeColor",
        "files",
    ];
    if obj.len() != EXPECTED_KEYS.len() || !EXPECTED_KEYS.iter().all(|k| obj.contains_key(*k)) {
        return Err(reject());
    }
    let edition = obj["edition"]
        .as_str()
        .filter(|e| matches!(*e, "customer-self-hosted" | "customer-managed"))
        .ok_or_else(reject)?
        .to_owned();
    let installation_id = obj["installationId"]
        .as_str()
        .filter(|id| is_uuid_lower(id))
        .ok_or_else(reject)?
        .to_owned();
    let name = obj["name"]
        .as_str()
        .and_then(|s| valid_human_text(s, 72))
        .ok_or_else(reject)?;
    let short_name = obj["shortName"]
        .as_str()
        .and_then(|s| valid_human_text(s, 20))
        .ok_or_else(reject)?;
    let default_language = obj["defaultLanguage"]
        .as_str()
        .filter(|l| matches!(*l, "de" | "en"))
        .ok_or_else(reject)?
        .to_owned();
    let default_theme = obj["defaultTheme"]
        .as_str()
        .filter(|t| matches!(*t, "light" | "dark" | "system"))
        .ok_or_else(reject)?
        .to_owned();
    let theme_color = obj["themeColor"]
        .as_str()
        .filter(|c| {
            c.strip_prefix('#')
                .is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        .ok_or_else(reject)?
        .to_owned();
    let files_obj = obj["files"].as_object().ok_or_else(reject)?;
    const FILE_KEYS: &[&str] = &[
        "logo",
        "icon192",
        "icon512",
        "maskable512",
        "appleTouchIcon",
    ];
    if files_obj.len() != FILE_KEYS.len() || !FILE_KEYS.iter().all(|k| files_obj.contains_key(*k)) {
        return Err(reject());
    }
    let parent = file.parent().ok_or_else(reject)?;
    let mut assets = BTreeMap::new();
    for (target, key, exact) in [
        ("brand/academy-logo.png", "logo", None),
        ("icons/icon-192.png", "icon192", Some(192)),
        ("icons/icon-512.png", "icon512", Some(512)),
        ("icons/maskable-512.png", "maskable512", Some(512)),
        ("icons/apple-touch-icon.png", "appleTouchIcon", Some(180)),
    ] {
        let rel = files_obj[key]
            .as_str()
            .filter(|s| valid_png_name(s))
            .ok_or_else(reject)?;
        let png = read_png_stripped(&parent.join(rel), exact).map_err(|_| reject())?;
        assets.insert(target.to_owned(), png);
    }
    for shared in [
        "brand/space-grotesk-latin-wght-normal.woff2",
        "brand/space-grotesk-OFL.txt",
    ] {
        let bytes = fs::read(public_root.join(shared)).map_err(|_| reject())?;
        assets.insert(shared.to_owned(), bytes);
    }
    let push_sw = fs::read(public_root.join("push-sw.js")).map_err(|_| reject())?;
    let short_json = serde_json::to_string(&short_name).map_err(|_| reject())?;
    let mut combined = format!("const PORTAL_PUSH_TITLE = {short_json};\n").into_bytes();
    combined.extend_from_slice(&push_sw);
    assets.insert("push-sw.js".to_owned(), combined);
    Ok((
        AcademyBrand {
            edition,
            installation_id,
            name,
            short_name,
            default_language,
            default_theme,
            theme_color,
        },
        assets,
    ))
}

fn safe_relative_path(raw: &str) -> Result<PathBuf, AcademyError> {
    let trimmed = raw.trim_start_matches("./");
    if trimmed.is_empty() || trimmed == "." {
        return Ok(PathBuf::new());
    }
    let mut out = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => {
                return Err(AcademyError::new(
                    "academy_git_archive",
                    "Could not archive the selected Git revision.",
                ));
            }
        }
    }
    Ok(out)
}

/// Extract `git archive --format=tar <revision>` into `destination` using `luminovia_backend::tar_read`.
pub fn extract_git_archive(
    repository: &Path,
    revision: &str,
    destination: &Path,
) -> Result<(), AcademyError> {
    let err = || {
        AcademyError::new(
            "academy_git_archive",
            "Could not archive the selected Git revision.",
        )
    };
    let output = Command::new("git")
        .args(["archive", "--format=tar", revision])
        .current_dir(repository)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| err())?;
    if !output.status.success() || output.stdout.len() > MAX_ARCHIVE_STREAM_BYTES {
        return Err(err());
    }
    let mut cursor = Cursor::new(output.stdout);
    let mut pax_global = PaxOverrides::default();
    let mut pax_next: Option<PaxOverrides> = None;
    let mut header = [0u8; TAR_BLOCK_SIZE];
    loop {
        if !read_exact_or_eof(&mut cursor, &mut header).map_err(|_| err())? {
            break;
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }
        verify_header_checksum(&header).map_err(|_| err())?;
        let typeflag = header[156];
        let raw_name = parse_c_str(&header[0..100]).map_err(|_| err())?;
        let prefix = parse_c_str(&header[345..500]).map_err(|_| err())?;
        let header_size = parse_octal_field(&header[124..136], false).map_err(|_| err())?;
        let padded = header_size.div_ceil(TAR_BLOCK_SIZE as u64) * TAR_BLOCK_SIZE as u64;
        if typeflag == b'g' || typeflag == b'x' {
            if header_size > 1024 * 1024 {
                return Err(err());
            }
            let mut pax_bytes = vec![0u8; header_size as usize];
            cursor.read_exact(&mut pax_bytes).map_err(|_| err())?;
            skip_exact(&mut cursor, padded - header_size).map_err(|_| err())?;
            let parsed = parse_pax_records(&pax_bytes, typeflag == b'g').map_err(|_| err())?;
            if typeflag == b'g' {
                pax_global = parsed;
            } else {
                pax_next = Some(parsed);
            }
            continue;
        }
        let next_ov = pax_next.take();
        let name_str = next_ov
            .as_ref()
            .and_then(|o| o.path.as_deref())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if prefix.is_empty() {
                    raw_name.to_owned()
                } else {
                    format!("{prefix}/{raw_name}")
                }
            });
        let size = next_ov
            .as_ref()
            .and_then(|o| o.size)
            .or(pax_global.size)
            .unwrap_or(header_size);
        let rel = safe_relative_path(&name_str)?;
        if rel.as_os_str().is_empty() || typeflag == b'5' {
            if !rel.as_os_str().is_empty() {
                fs::create_dir_all(destination.join(&rel)).map_err(|_| err())?;
            }
            skip_exact(&mut cursor, padded).map_err(|_| err())?;
            continue;
        }
        if typeflag == b'0' || typeflag == 0 {
            let dest = destination.join(&rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|_| err())?;
            }
            let mut remaining = size;
            let mut file = File::create(&dest).map_err(|_| err())?;
            let mut buf = [0u8; 8192];
            while remaining > 0 {
                let to_read = remaining.min(buf.len() as u64) as usize;
                let n = cursor.read(&mut buf[..to_read]).map_err(|_| err())?;
                if n == 0 {
                    return Err(err());
                }
                file.write_all(&buf[..n]).map_err(|_| err())?;
                remaining -= n as u64;
            }
            skip_exact(&mut cursor, padded - size).map_err(|_| err())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(mode) = parse_octal_field(&header[100..108], true) {
                    let _ = fs::set_permissions(
                        &dest,
                        fs::Permissions::from_mode((mode as u32) & 0o777),
                    );
                }
            }
            continue;
        }
        if typeflag == b'2' {
            let link_target = next_ov
                .as_ref()
                .and_then(|o| o.linkpath.as_deref())
                .map(str::to_owned)
                .unwrap_or_else(|| parse_c_str(&header[157..257]).unwrap_or("").to_owned());
            skip_exact(&mut cursor, padded).map_err(|_| err())?;
            let dest = destination.join(&rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|_| err())?;
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(&link_target, &dest).map_err(|_| err())?;
            #[cfg(not(unix))]
            let _ = link_target;
            continue;
        }
        skip_exact(&mut cursor, padded).map_err(|_| err())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_validator_strips_metadata_and_rejects_bad_crc_or_dimensions() {
        let mut sig_and_ihdr = Vec::from(*b"\x89PNG\r\n\x1a\n");
        let add_chunk = |out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            let mut crc = Crc::new();
            crc.update(kind);
            crc.update(data);
            out.extend_from_slice(&crc.sum().to_be_bytes());
        };
        let mut ihdr = [0u8; 13];
        ihdr[0..4].copy_from_slice(&192u32.to_be_bytes());
        ihdr[4..8].copy_from_slice(&192u32.to_be_bytes());
        ihdr[8] = 8;
        ihdr[9] = 6;
        add_chunk(&mut sig_and_ihdr, b"IHDR", &ihdr);
        add_chunk(&mut sig_and_ihdr, b"tEXt", b"Comment\0strip-me");
        add_chunk(&mut sig_and_ihdr, b"IDAT", b"abc");
        add_chunk(&mut sig_and_ihdr, b"IEND", b"");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("icon.png");
        fs::write(&path, &sig_and_ihdr).unwrap();
        let cleaned = read_png_stripped(&path, Some(192)).unwrap();
        assert!(!cleaned.windows(4).any(|w| w == b"tEXt"));
        assert!(read_png_stripped(&path, Some(512)).is_err());

        let mut bad = sig_and_ihdr.clone();
        let last = bad.len() - 1;
        bad[last] ^= 0xff;
        fs::write(&path, &bad).unwrap();
        assert!(read_png_stripped(&path, Some(192)).is_err());
    }
}
