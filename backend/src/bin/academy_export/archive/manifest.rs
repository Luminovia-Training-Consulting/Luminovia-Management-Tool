//! Copy the approved snapshot into the public manifest. Storage paths travel
//! only in the private list retained for the subsequent object transfer.
use super::super::{FileRecord, invalid, line, snapshot_dao};
use super::{Retained, start};
use luminovia_backend::identifiers::canonical_uuid;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{self, BufRead, Write};
use zip::{ZipWriter, write::StreamWriter};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    installation_id: String,
    edition: String,
    release: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    captured_at: Option<String>,
}

impl Metadata {
    fn check(&self, expected: &Self) -> io::Result<()> {
        if expected.captured_at.is_some()
            || !canonical_uuid(&self.installation_id)
            || !matches!(
                self.edition.as_str(),
                "customer-managed" | "customer-self-hosted"
            )
            || self.release.len() != 40
            || !self
                .release
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || self.installation_id != expected.installation_id
            || self.edition != expected.edition
            || self.release != expected.release
        {
            return Err(invalid());
        }
        Ok(())
    }
}

fn file(bytes: &[u8], out: &mut impl Write, ids: &mut HashSet<String>) -> io::Result<Retained> {
    let record: FileRecord = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    record.validate()?;
    if !ids.insert(record.id.clone()) {
        return Err(invalid());
    }
    let sha256 = record.sha256.ok_or_else(invalid)?;
    // Never use a user-supplied filename as a ZIP member name.
    let public = serde_json::json!({
        "id": record.id,
        "document_id": record.document_id,
        "version": record.version,
        "archive_path": format!("files/{}", record.id),
        "original_name": record.original_name,
        "mime_type": record.mime_type,
        "size_bytes": record.size_bytes,
        "sha256": sha256,
    });
    writeln!(out, "{public}")?;
    Ok(Retained {
        object_path: record.object_path,
        id: record.id,
        size_bytes: record.size_bytes,
        sha256,
    })
}

pub(super) fn write(
    input: &mut impl BufRead,
    archive: &mut ZipWriter<StreamWriter<impl Write>>,
) -> io::Result<Vec<Retained>> {
    let mut buffer = Vec::new();
    line(input, &mut buffer)?;
    let expected: Metadata = serde_json::from_slice(&buffer).map_err(|_| invalid())?;
    let mut ids = HashSet::new();
    let mut files = Vec::new();
    line(input, &mut buffer)?;
    for &(section, _) in snapshot_dao::SECTIONS {
        if buffer != format!("@{section}\n").as_bytes() {
            return Err(invalid());
        }
        if section == "metadata" {
            line(input, &mut buffer)?;
            let metadata: Metadata = serde_json::from_slice(&buffer).map_err(|_| invalid())?;
            metadata.check(&expected)?;
            start(archive, "metadata.json")?;
            let mut public = serde_json::to_value(metadata)?;
            public["format"] = "luminovia-academy-export/1".into();
            writeln!(archive, "{public}")?;
            line(input, &mut buffer)?;
            continue;
        }
        start(archive, &format!("{section}.jsonl"))?;
        loop {
            line(input, &mut buffer)?;
            if buffer.starts_with(b"@") {
                break;
            }
            if !buffer.starts_with(b"{") || !buffer.ends_with(b"}\n") {
                return Err(invalid());
            }
            if section == "files" {
                files.push(file(&buffer, archive, &mut ids)?);
            } else {
                // Preserve validated decimal values and timestamps byte for byte.
                serde_json::from_slice::<serde::de::IgnoredAny>(&buffer).map_err(|_| invalid())?;
                archive.write_all(&buffer)?;
            }
        }
    }
    if buffer != b"@complete\n" {
        return Err(invalid());
    }
    // A separate acknowledgement confirms that the snapshot producer exited
    // successfully. Do not wait for EOF here: the same pipe carries file bytes.
    line(input, &mut buffer)?;
    if buffer != b"@sealed\n" {
        return Err(invalid());
    }
    Ok(files)
}
