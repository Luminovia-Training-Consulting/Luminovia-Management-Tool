//! Private stdin/stdout only. The reader returns ranges into the same signed
//! buffer; no archive path is ever resolved against the host filesystem.
use super::{
    archive_writer,
    browser_inventory::{self, Entry},
};
use sha2::{Digest, Sha256};
use std::io::{self, Cursor, Read, Write};
use zip::{CompressionMethod, ZipArchive};

const LIMIT: usize = 65 * 1024 * 1024;

const INVALID: &str = "Unexpected entry in customer browser archive.";
type Files<'a> = std::collections::BTreeMap<&'a str, &'a [u8]>;
#[derive(serde::Deserialize)]
struct Request {
    brand: serde_json::Value,
    contract: Option<super::catalogue::Contract>,
    #[serde(default)]
    files: Vec<Entry>,
}

fn validate(
    files: &Files<'_>,
    request: &Request,
    sbom_only: bool,
    archive: Option<&[u8]>,
) -> Result<(), &'static str> {
    let brand = &request.brand;
    if !sbom_only {
        let contract = request.contract.as_ref().ok_or(INVALID)?;
        if browser_inventory::FIXED
            .iter()
            .any(|&p| !p.starts_with("api/") && !files.contains_key(p))
            || !files.contains_key("api/openapi.json")
        {
            return Err("Required customer browser files are missing.");
        }
        let needs_workbox = files
            .get("sw.js")
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .is_some_and(|sw| sw.contains("workbox-"));
        if (needs_workbox && !files.keys().any(|p| p.starts_with("workbox-")))
            || !files
                .keys()
                .any(|p| p.starts_with("assets/") && p.ends_with(".js"))
        {
            return Err("Required PWA/runtime chunks are missing.");
        }
        let api = super::browser_shell::validate(files, brand, contract.version().ok_or(INVALID)?)?;
        contract.validate(
            api,
            files.get("api/workflows.json").copied(),
            brand,
            archive,
        )?;
        super::clients::validate(files, archive.is_none())?;
        for (path, bytes) in files {
            if path.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(ext, "js" | "css" | "html" | "json" | "webmanifest" | "txt")
            }) && super::browser_secrets::contains(
                std::str::from_utf8(bytes).map_err(|_| INVALID)?,
            ) {
                return Err("Unapproved private material in customer browser output.");
            }
        }
    }
    super::browser_sbom::validate(
        files,
        brand["sourceRevision"].as_str().ok_or(INVALID)?,
        brand["edition"].as_str().ok_or(INVALID)?,
    )
}

// A bounded JSON header precedes either the original ZIP or the sorted
// file bytes. Validate in the same process, without a second payload copy.
pub(crate) fn run(mode: &str) -> Result<(), &'static str> {
    let mut raw = Vec::new();
    const HEADER: usize = 8 * 1024 * 1024;
    let max = LIMIT + HEADER;
    io::stdin()
        .lock()
        .take((max + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|_| INVALID)?;
    let n = raw.iter().position(|&b| b == b'\n').ok_or(INVALID)?;
    if n > HEADER || raw.len() - n - 1 > LIMIT {
        return Err(INVALID);
    }
    let request: Request = serde_json::from_slice(&raw[..n]).map_err(|_| INVALID)?;
    let payload = &raw[n + 1..];
    let result = if mode == "--browser-index" {
        let index = ranges(payload).ok_or(INVALID)?;
        let files = index
            .iter()
            .map(|(path, start, size)| (path.as_str(), &payload[*start..*start + *size]))
            .collect();
        validate(&files, &request, false, Some(payload))?;
        serde_json::to_vec(&index).map_err(|_| INVALID)?
    } else {
        let only = mode == "--browser-sbom";
        let allowed = if only {
            browser_inventory::bounded(&request.files)
        } else {
            browser_inventory::valid(&request.files)
        };
        if !allowed {
            return Err(INVALID);
        }
        let files = split(&request.files, payload).ok_or(INVALID)?;
        validate(&files.iter().copied().collect(), &request, only, None)?;
        if only {
            b"ok".to_vec()
        } else {
            archive_writer::write(&files)
                .filter(|bytes| bytes.len() <= LIMIT)
                .ok_or(INVALID)?
        }
    };
    io::stdout().lock().write_all(&result).map_err(|_| INVALID)
}

fn split<'a>(rows: &'a [Entry], raw: &'a [u8]) -> Option<Vec<(&'a str, &'a [u8])>> {
    let mut rest = raw;
    let mut files = Vec::with_capacity(rows.len());
    for row in rows {
        let (body, next) = rest.split_at_checked(row.bytes as usize)?;
        if luminovia_domain::hex::encode_lower(&Sha256::digest(body)) != row.sha256 {
            return None;
        }
        files.push((row.path.as_str(), body));
        rest = next;
    }
    if !rest.is_empty() {
        return None;
    }
    Some(files)
}

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn ranges(raw: &[u8]) -> Option<Vec<(String, usize, usize)>> {
    // Check the classic single-disk directory count before allocating the index.
    let tail = raw.get(raw.len().checked_sub(22)?..)?;
    let count = word(tail, 10)?;
    if !tail.starts_with(b"PK\x05\x06\0\0\0\0")
        || word(tail, 20)? != 0
        || !(1..=1024).contains(&count)
        || word(tail, 8)? != count
    {
        return None;
    }
    let mut zip = ZipArchive::new(Cursor::new(raw)).ok()?;
    if zip.len() != count
        || zip.offset() != 0
        || zip.has_duplicate_names()
        || zip.has_overlapping_entries().ok()?
    {
        return None;
    }
    let directory = usize::try_from(zip.central_directory_start()).ok()?;
    let mut index = std::collections::BTreeMap::new();
    let mut total = 0usize;
    for i in 0..count {
        let mut file = zip.by_index(i).ok()?;
        if file.compression() != CompressionMethod::Stored
            || file.encrypted()
            || !file.is_file()
            || file.unix_mode() != Some(0o100644)
            || file.size() != file.compressed_size()
            || !(1..=16 * 1024 * 1024).contains(&file.size())
        {
            return None;
        }
        let size = file.size() as usize;
        total += size;
        if total > 64 * 1024 * 1024 {
            return None;
        }
        let name = std::str::from_utf8(file.name_raw()).ok()?;
        let path = name.strip_prefix("browser/")?;
        if !browser_inventory::approved(path) || file.name().ok()?.as_ref() != name {
            return None;
        }
        let start = usize::try_from(file.data_start()?).ok()?;
        let end = start.checked_add(size)?;
        let local = raw.get(usize::try_from(file.header_start()).ok()?..start)?;
        let central = raw.get(usize::try_from(file.central_header_start()).ok()?..)?;
        let flags = word(local, 6)?;
        if end > directory
            || !local.starts_with(b"PK\x03\x04")
            || word(local, 8)? != 0
            || flags != word(central, 8)?
            || flags & !0x808 != 0
            || local.get(30..30 + word(local, 26)?)? != name.as_bytes()
            || (flags & 8 == 0 && local.get(14..26)? != central.get(16..28)?)
        {
            return None;
        }
        // Earlier zip.js releases wrote a trailing descriptor, with an
        // optional signature. Its CRC and lengths must match the directory.
        if flags & 8 != 0 {
            let trailer = raw.get(end..directory)?;
            let expected = central.get(16..28)?;
            if !trailer.starts_with(expected)
                && !trailer
                    .strip_prefix(b"PK\x07\x08")
                    .is_some_and(|d| d.starts_with(expected))
            {
                return None;
            }
        }
        let key = path.to_ascii_lowercase();
        if index.insert(key, (path.to_owned(), start, size)).is_some() {
            return None;
        }
        // by_index validates CRC on EOF. Never trust raw central sizes alone.
        if io::copy(&mut file, &mut io::sink()).ok()? != size as u64 {
            return None;
        }
    }
    Some(index.into_values().collect())
}
