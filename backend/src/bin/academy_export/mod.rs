//! Read-only, pipe-based handover. No HTTP, Docker, SQL or key access from
//! this filter. An incomplete snapshot can never emit the terminal marker.
mod queries;
use luminovia_backend::file_verification::FILE_VALIDATION_RECEIPT;
use serde::Deserialize;
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

const LIMIT: u64 = 16 * 1024 * 1024;
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "incomplete Academy snapshot")
}

pub(super) fn dispatch(arg: &std::ffi::OsStr) -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    if arg == "--offboard-read" {
        queries::emit(&mut out)?;
    } else if arg == "--offboard-filter" {
        snapshot(io::stdin().lock(), &mut out)?;
    } else {
        return Err(invalid());
    }
    out.flush()
}

#[derive(Deserialize)]
struct Evidence<'a> {
    kind: &'a str,
    scanner_version: Option<String>,
    attendance: bool,
    resource: bool,
    exam: bool,
}
impl Evidence<'_> {
    fn approved(&self) -> bool {
        match self.kind {
            "participant_submission" => true, // selected by the active version and its expected digest
            "material" if self.resource || self.exam => true,
            "material" if self.attendance => self.scanner_version.as_deref().is_some_and(|v| {
                v.starts_with("ClamAV ")
                    || v == FILE_VALIDATION_RECEIPT
                    || v == "Academy file validation v1 (no malware scan)"
            }),
            _ => false,
        }
    }
}
fn redact_file(input: &[u8]) -> io::Result<Option<Value>> {
    let proof: Evidence<'_> = serde_json::from_slice(input).map_err(|_| invalid())?;
    if !proof.approved() {
        return Ok(None);
    }
    let mut item: Value = serde_json::from_slice(input).map_err(|_| invalid())?;
    // Export storage metadata needed by the local packer only. The packer
    // removes object_path before serialising files.jsonl to the archive.
    item.as_object_mut().ok_or_else(invalid)?.retain(|key, _| {
        matches!(
            key.as_str(),
            "id" | "document_id"
                | "version"
                | "object_path"
                | "original_name"
                | "mime_type"
                | "size_bytes"
                | "sha256"
        )
    });
    Ok(Some(item))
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
    let mut buf = Vec::new();
    line(&mut input, &mut buf)?;
    for &(section, _) in queries::SECTIONS {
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
                "files" => {
                    if let Some(item) = redact_file(&buf)? {
                        writeln!(out, "{item}")?
                    }
                }
                _ => out.write_all(&buf)?, // preserve decimal precision and snapshot bytes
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
