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

pub(crate) fn run(write: bool) -> Option<()> {
    let mut raw = Vec::new();
    io::stdin()
        .lock()
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() > LIMIT {
        return None;
    }
    let result = if write { pack(&raw)? } else { ranges(&raw)? };
    io::stdout().lock().write_all(&result).ok()
}

// One JSON inventory line followed by the declared, sorted payloads.
fn pack(raw: &[u8]) -> Option<Vec<u8>> {
    let n = raw.iter().position(|&b| b == b'\n')?;
    if n > 1024 * 1024 {
        return None;
    }
    let rows: Vec<Entry> = serde_json::from_slice(&raw[..n]).ok()?;
    if !browser_inventory::valid(&rows) {
        return None;
    }
    let mut rest = &raw[n + 1..];
    let mut files = Vec::with_capacity(rows.len());
    for row in &rows {
        let (body, next) = rest.split_at_checked(row.bytes as usize)?;
        if format!("{:x}", Sha256::digest(body)) != row.sha256 {
            return None;
        }
        files.push((row.path.as_str(), body));
        rest = next;
    }
    if !rest.is_empty() {
        return None;
    }
    archive_writer::write(&files).filter(|bytes| bytes.len() <= LIMIT)
}

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn ranges(raw: &[u8]) -> Option<Vec<u8>> {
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
    serde_json::to_vec(&index.into_values().collect::<Vec<_>>()).ok()
}
