//! Read-only, pipe-based handover. No HTTP, Docker, SQL or key access from
//! this filter. An incomplete snapshot can never emit the terminal marker.
mod archive;
mod course_dao;
mod files_dao;
mod people_dao;
mod snapshot_dao;
#[cfg(test)]
mod tests;
use luminovia_backend::file_verification::accepted_file_receipt;
use luminovia_backend::{
    identifiers::canonical_uuid,
    upload_policy::{MAX_FILE_SIZE, canonical_sha256},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

const LIMIT: u64 = 16 * 1024 * 1024;
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "incomplete Academy snapshot")
}

pub(super) fn dispatch(arg: &std::ffi::OsStr) -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    if arg == "--offboard-pack" {
        return archive::pack(io::stdin().lock(), out, io::stderr().lock());
    } else if arg == "--offboard-read" {
        snapshot_dao::emit(&mut out)?;
    } else if arg == "--offboard-filter" {
        snapshot(io::stdin().lock(), &mut out)?;
    } else {
        return Err(invalid());
    }
    out.flush()
}

// Only this closed set crosses the private pipe to the packer. It removes
// object_path before writing the public manifest inside the encrypted ZIP.
#[derive(Deserialize, Serialize)]
struct FileRecord {
    id: String,
    document_id: String,
    version: u32,
    object_path: String,
    original_name: String,
    mime_type: String,
    size_bytes: u64,
    sha256: Option<String>,
}

impl FileRecord {
    // Reject an inconsistent object before it reaches the packer. Only
    // approved rows must have complete metadata, since unrelated versions
    // can legitimately lack a clean object or digest.
    fn validate(&self) -> io::Result<()> {
        let mut parts = self.object_path.split('/');
        if !(1..=MAX_FILE_SIZE as u64).contains(&self.size_bytes)
            || !self.sha256.as_deref().is_some_and(canonical_sha256)
            || !parts.next().is_some_and(canonical_uuid)
            || !canonical_uuid(&self.document_id)
            || !canonical_uuid(&self.id)
            || parts.next() != Some(self.document_id.as_str())
            || parts.next() != Some(self.id.as_str())
            || parts.next().is_some()
        {
            return Err(invalid());
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Evidence<'a> {
    kind: &'a str,
    scanner_version: Option<String>,
    // This flag is only a link, never approval. A distinct required key
    // also prevents a legacy filter from accepting the new proof shape.
    attendance_link: bool,
    scope: Option<String>,
    document_status: Option<String>,
    document_mime: Option<String>,
    current_version: Option<bool>,
    owner_matches: Option<bool>,
    uploader_matches: Option<bool>,
    resource: bool,
    exam: bool,
    #[serde(flatten)]
    metadata: FileRecord,
}
impl Evidence<'_> {
    fn approved(&self, edition: &str) -> bool {
        match self.kind {
            "participant_submission" => true, // selected by the active version and its expected digest
            "material" if self.resource || self.exam => true,
            "material" if self.attendance_link => {
                self.current_version == Some(true)
                    && self.metadata.version == 1
                    && self.scope.as_deref() == Some("personal")
                    && self.document_status.as_deref() == Some("clean")
                    && self.owner_matches == Some(true)
                    && self.uploader_matches == Some(true)
                    && self.document_mime.as_deref() == Some("application/pdf")
                    && self.metadata.mime_type == "application/pdf"
                    && self
                        .scanner_version
                        .as_deref()
                        .is_some_and(|v| accepted_file_receipt(v, edition))
            }
            _ => false,
        }
    }
}
fn write_file(input: &[u8], edition: &str, out: &mut impl Write) -> io::Result<()> {
    let proof: Evidence<'_> = serde_json::from_slice(input).map_err(|_| invalid())?;
    if proof.approved(edition) {
        proof.metadata.validate()?;
        serde_json::to_writer(&mut *out, &proof.metadata)?;
        out.write_all(b"\n")?;
    }
    Ok(())
}

fn line(input: &mut impl BufRead, buffer: &mut Vec<u8>) -> io::Result<()> {
    buffer.clear();
    let len = input.take(LIMIT + 1).read_until(b'\n', buffer)?;
    if len as u64 > LIMIT || buffer.last() != Some(&b'\n') {
        return Err(invalid());
    }
    Ok(())
}

fn snapshot(mut input: impl BufRead, out: &mut impl Write) -> io::Result<()> {
    let mut edition = None;
    let mut buf = Vec::new();
    line(&mut input, &mut buf)?;
    for &(section, _) in snapshot_dao::SECTIONS {
        if buf != format!("@{section}\n").as_bytes() {
            return Err(invalid());
        }
        out.write_all(&buf)?;
        let mut seen = false;
        loop {
            line(&mut input, &mut buf)?;
            if buf.starts_with(b"@") {
                break;
            }
            if !buf.starts_with(b"{") || !buf.ends_with(b"}\n") {
                return Err(invalid());
            }
            match section {
                "metadata" => {
                    let mut item: Value = serde_json::from_slice(&buf).map_err(|_| invalid())?;
                    if seen
                        || !matches!(
                            item["edition"].as_str(),
                            Some("customer-managed" | "customer-self-hosted")
                        )
                        || item["pending"] != false
                    {
                        return Err(invalid());
                    }
                    edition = item["edition"].as_str().map(str::to_owned);
                    item.as_object_mut().ok_or_else(invalid)?.remove("pending");
                    writeln!(out, "{item}")?;
                }
                "courses" => {
                    let mut item: Value = serde_json::from_slice(&buf).map_err(|_| invalid())?;
                    // A join URL can include a reusable access token. Also
                    // suppress mixed-case and noncanonical HTTP addresses.
                    if item["delivery_type"] == "online"
                        && item["venue"].as_str().is_some_and(|v| {
                            let value = v.trim();
                            ["https://", "http://"].iter().any(|prefix| {
                                value
                                    .get(..prefix.len())
                                    .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
                            })
                        })
                    {
                        item["venue"] = Value::String(String::new());
                    }
                    writeln!(out, "{item}")?;
                }
                "files" => write_file(&buf, edition.as_deref().ok_or_else(invalid)?, out)?,
                _ => {
                    // Validate framing without re-encoding decimals or changing
                    // the source snapshot. A malformed record must never seal.
                    serde_json::from_slice::<serde::de::IgnoredAny>(&buf).map_err(|_| invalid())?;
                    out.write_all(&buf)?;
                }
            }
            seen = true;
        }
        if !seen && section == "metadata" {
            return Err(invalid());
        }
    }
    if buf != b"@complete\n" || !input.fill_buf()?.is_empty() {
        return Err(invalid());
    }
    out.write_all(&buf)
}
