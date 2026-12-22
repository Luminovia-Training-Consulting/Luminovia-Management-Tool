//! Offline handover. Only the Linux host module starts external processes.
//! The private snapshot filter never emits a terminal marker on failure.
#[cfg(target_os = "linux")]
mod archive {
    //! ZIP bytes go directly to the age encryptor.
    //! The parent supplies Storage responses only after the database has exited.
    mod manifest {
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
            fn check(&self, id: &str, edition: &str, release: &str) -> io::Result<()> {
                if !canonical_uuid(&self.installation_id)
                    || !matches!(
                        self.edition.as_str(),
                        "customer-managed" | "customer-self-hosted"
                    )
                    || self.release.len() != 40
                    || !self
                        .release
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                    || self.installation_id != id
                    || self.edition != edition
                    || self.release != release
                {
                    return Err(invalid());
                }
                Ok(())
            }
        }

        fn file(
            bytes: &[u8],
            out: &mut impl Write,
            ids: &mut HashSet<String>,
        ) -> io::Result<Retained> {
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
            mut input: &mut dyn BufRead,
            id: &str,
            edition: &str,
            release: &str,
            archive: &mut ZipWriter<StreamWriter<impl Write>>,
        ) -> io::Result<Vec<Retained>> {
            let mut buffer = Vec::new();
            let mut ids = HashSet::new();
            let mut files = Vec::new();
            line(&mut input, &mut buffer)?;
            for &(section, _) in snapshot_dao::SECTIONS {
                if buffer != format!("@{section}\n").as_bytes() {
                    return Err(invalid());
                }
                if section == "metadata" {
                    line(&mut input, &mut buffer)?;
                    let metadata: Metadata =
                        serde_json::from_slice(&buffer).map_err(|_| invalid())?;
                    metadata.check(id, edition, release)?;
                    start(archive, "metadata.json")?;
                    let mut public = serde_json::to_value(metadata)?;
                    public["format"] = "luminovia-academy-export/1".into();
                    writeln!(archive, "{public}")?;
                    line(&mut input, &mut buffer)?;
                    continue;
                }
                start(archive, &format!("{section}.jsonl"))?;
                loop {
                    line(&mut input, &mut buffer)?;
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
                        serde_json::from_slice::<serde::de::IgnoredAny>(&buffer)
                            .map_err(|_| invalid())?;
                        archive.write_all(&buffer)?;
                    }
                }
            }
            if buffer != b"@complete\n" {
                return Err(invalid());
            }
            if !input.fill_buf()?.is_empty() {
                return Err(invalid());
            }
            Ok(files)
        }
    }
    mod objects {
        //! Verify each object's raw byte count and hash before requesting the next.
        use super::super::{host::Source, invalid};
        use super::{Retained, start};
        use sha2::{Digest, Sha256};
        use std::io::{self, Write};
        use zip::{ZipWriter, write::StreamWriter};

        pub(super) fn write(
            source: &impl Source,
            archive: &mut ZipWriter<StreamWriter<impl Write>>,
            files: Vec<Retained>,
        ) -> io::Result<()> {
            let mut buffer = vec![0_u8; 64 * 1024];
            for file in files {
                start(archive, &format!("files/{}", file.id))?;
                source.object(&file.object_path, |input| {
                    let mut digest = Sha256::new();
                    let mut remaining = file.size_bytes;
                    while remaining > 0 {
                        let count = remaining.min(buffer.len() as u64) as usize;
                        let chunk = &mut buffer[..count];
                        input.read_exact(chunk)?;
                        digest.update(&*chunk);
                        archive.write_all(chunk)?;
                        remaining -= count as u64;
                    }
                    if input.read(&mut buffer[..1])? != 0
                        || luminovia_backend::hex::encode_lower(&digest.finalize()) != file.sha256
                    {
                        return Err(invalid());
                    }
                    Ok(())
                })?;
            }
            Ok(())
        }
    }
    use super::host::Source;
    use std::io::{self, Write};
    use zip::{
        CompressionMethod, ZipWriter,
        write::{SimpleFileOptions, StreamWriter},
    };

    struct Retained {
        object_path: String,
        id: String,
        size_bytes: u64,
        sha256: String,
    }

    fn start(archive: &mut ZipWriter<StreamWriter<impl Write>>, name: &str) -> io::Result<()> {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o600)
            .large_file(true);
        archive.start_file(name, options)?;
        Ok(())
    }

    pub(super) fn pack(
        source: &impl Source,
        out: impl Write,
        id: &str,
        edition: &str,
        release: &str,
    ) -> io::Result<()> {
        let mut archive = ZipWriter::new_stream(out);
        // Source returns only after every database producer has exited successfully.
        let files = source
            .database(|reader| manifest::write(reader, id, edition, release, &mut archive))?;
        objects::write(source, &mut archive, files)?;
        archive.finish()?.flush()
    }
    #[cfg(test)]
    mod tests {
        use serde_json::{Value, json};
        use sha2::{Digest, Sha256};
        use std::io::{BufReader, Cursor, Read};
        use zip::ZipArchive;

        use super::super::host::Containers;
        use super::super::snapshot_dao::SECTIONS;
        use super::{Source, pack};
        use std::{
            cell::RefCell,
            io::{self, BufRead},
            path::Path,
        };

        struct Input<'a> {
            snapshot: &'a [u8],
            bodies: &'a [&'a [u8]],
            requests: RefCell<Vec<String>>,
        }
        impl<'a> Input<'a> {
            fn new(snapshot: &'a str, bodies: &'a [&'a [u8]]) -> Self {
                Self {
                    snapshot: snapshot.as_bytes(),
                    bodies,
                    requests: RefCell::default(),
                }
            }
            fn write(&self, out: impl io::Write) -> io::Result<()> {
                pack(self, out, SITE, "customer-managed", &"b".repeat(40))
            }
        }
        impl Source for Input<'_> {
            fn containers(&self, _: &Path, _: &str) -> io::Result<Containers> {
                unreachable!()
            }
            fn database<T>(
                &self,
                consume: impl FnOnce(&mut dyn BufRead) -> io::Result<T>,
            ) -> io::Result<T> {
                consume(&mut BufReader::with_capacity(7, self.snapshot))
            }
            fn object<T>(
                &self,
                path: &str,
                consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
            ) -> io::Result<T> {
                let mut requests = self.requests.borrow_mut();
                let mut bytes = self.bodies[requests.len()];
                requests.push(path.into());
                consume(&mut bytes)
            }
        }
        const SITE: &str = "11111111-1111-4111-8111-111111111111";
        const OWNER: &str = "22222222-2222-4222-8222-222222222222";
        const DOC: &str = "33333333-3333-4333-8333-333333333333";
        const FIRST: &str = "44444444-4444-4444-8444-444444444444";
        const SECOND: &str = "55555555-5555-4555-8555-555555555555";
        const COURSE: &str = "{\"title\":\"Fiktiver Kurs – Å\",\"amount\":123.450000000000001}\n";

        fn file(id: &str, data: &[u8]) -> Value {
            json!({
                "id": id, "document_id": DOC, "version": if id == FIRST {1} else {2},
                "object_path": format!("{OWNER}/{DOC}/{id}"),
                "original_name": "../../original.pdf", "mime_type": "application/pdf",
                "sha256": luminovia_backend::hex::encode_lower(&Sha256::digest(data)), "size_bytes": data.len()
            })
        }

        fn snapshot(files: &[Value]) -> String {
            let mut meta = json!({"installation_id":SITE,"edition":"customer-managed","release":"b".repeat(40)});
            let mut input = String::new();
            meta["captured_at"] = json!("2026-11-22T00:00:00Z");
            for &(name, _) in SECTIONS {
                input.push_str(&format!("@{name}\n"));
                match name {
                    "metadata" => input.push_str(&format!("{meta}\n")),
                    "courses" => input.push_str(COURSE),
                    "files" => {
                        for row in files {
                            input.push_str(&format!("{row}\n"));
                        }
                    }
                    _ => {}
                }
            }
            input.push_str("@complete\n");
            input
        }

        fn member(archive: &mut ZipArchive<Cursor<Vec<u8>>>, name: &str) -> Vec<u8> {
            let mut contents = Vec::new();
            archive
                .by_name(name)
                .unwrap()
                .read_to_end(&mut contents)
                .unwrap();
            contents
        }

        #[test]
        fn binary_frames_cross_buffers_and_only_public_metadata_enters_zip() {
            // Include an apparent end marker inside an object and span two digest chunks.
            let mut first = vec![0xff; 65534];
            first.extend_from_slice(b"@ok\n\0@done\n");
            let second = b"\x1f\x8b\x08\x00\xfe";
            let files = [file(FIRST, &first), file(SECOND, second)];
            let snapshot = snapshot(&files);
            let bodies = [first.as_slice(), second.as_slice()];
            let source = Input::new(&snapshot, &bodies);
            let mut bytes = Vec::new();
            source.write(&mut bytes).unwrap();
            assert_eq!(
                *source.requests.borrow(),
                [
                    format!("{OWNER}/{DOC}/{FIRST}"),
                    format!("{OWNER}/{DOC}/{SECOND}")
                ]
            );

            let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
            assert_eq!(archive.len(), SECTIONS.len() + files.len());
            let meta: Value =
                serde_json::from_slice(&member(&mut archive, "metadata.json")).unwrap();
            assert_eq!(
                meta,
                json!({"format":"luminovia-academy-export/1","installation_id": SITE,
        "edition":"customer-managed","release":"b".repeat(40),"captured_at":"2026-11-22T00:00:00Z"})
            );
            for &(name, _) in SECTIONS {
                if !matches!(name, "metadata" | "files") {
                    let body = member(&mut archive, &format!("{name}.jsonl"));
                    assert_eq!(
                        body,
                        if name == "courses" {
                            COURSE.as_bytes()
                        } else {
                            &[]
                        }
                    );
                }
            }
            let manifest = String::from_utf8(member(&mut archive, "files.jsonl")).unwrap();
            assert!(!manifest.contains("object_path") && !manifest.contains(OWNER));
            assert_eq!(manifest.lines().count(), files.len());
            for (row, mut expected) in manifest.lines().zip(files) {
                expected.as_object_mut().unwrap().remove("object_path");
                let id = expected["id"].as_str().unwrap();
                let path = format!("files/{id}");
                let bytes = member(&mut archive, &path);
                assert_eq!(
                    bytes,
                    if id == FIRST {
                        first.as_slice()
                    } else {
                        second.as_slice()
                    }
                );
                expected["archive_path"] = json!(path);
                assert_eq!(serde_json::from_str::<Value>(row).unwrap(), expected);
            }
        }

        fn rejected_before_storage(input: &str) {
            let source = Input::new(input, &[]);
            assert!(source.write(io::sink()).is_err());
            assert!(source.requests.borrow().is_empty());
        }

        #[test]
        fn unsealed_stale_or_malformed_snapshot_never_requests_storage() {
            let valid = snapshot(&[file(FIRST, b"x")]);
            for invalid in [
                valid.replacen(SITE, OWNER, 1),
                valid.replacen("customer-managed", "customer-self-hosted", 1),
                valid.replace("customer-managed", "internal"),
                valid.replacen(&"b".repeat(40), &"c".repeat(40), 1),
                valid.replace(&"b".repeat(40), &"B".repeat(40)),
                valid.replace("@classes\n", ""),
                valid.replace("@templates\n", "@templates\n{bad}\n"),
                valid.replace("@complete\n", ""),
                valid.replace("@complete\n", "@aborted\n"),
                format!("{valid}trailing"),
            ] {
                rejected_before_storage(&invalid);
            }
        }

        #[test]
        fn rejects_duplicate_versions_unsafe_paths_and_invalid_file_metadata_before_any_download() {
            let good = file(FIRST, b"x");
            rejected_before_storage(&snapshot(&[good.clone(), good.clone()]));
            for (key, bad) in [
                ("object_path", json!("../wrong")),
                ("object_path", json!(format!("{OWNER}/{DOC}/{FIRST}"))),
                ("object_path", json!(format!("{OWNER}/{SITE}/{SECOND}"))),
                (
                    "object_path",
                    json!(format!("{OWNER}/{DOC}/{SECOND}/extra")),
                ),
                ("id", json!("../../original.pdf")),
                ("sha256", Value::Null),
                ("sha256", json!("A".repeat(64))),
                ("size_bytes", json!(0)),
                ("size_bytes", json!(104_857_601)),
                ("size_bytes", json!(false)),
            ] {
                let mut other = file(SECOND, b"y");
                other[key] = bad;
                rejected_before_storage(&snapshot(&[good.clone(), other]));
            }
        }

        #[test]
        fn failed_storage_response_stops_before_next_request() {
            let header = snapshot(&[file(FIRST, b"abc"), file(SECOND, b"next")]);
            for response in ["", "ab", "abd", "abcd", "abc@ok\n"] {
                let objects = [response.as_bytes()];
                let source = Input::new(&header, &objects);
                assert!(source.write(io::sink()).is_err());
                assert_eq!(
                    *source.requests.borrow(),
                    [format!("{OWNER}/{DOC}/{FIRST}")]
                );
            }
        }

        #[test]
        fn empty_self_hosted_export_has_no_storage_requests() {
            let header = snapshot(&[]).replace("customer-managed", "customer-self-hosted");
            let source = Input::new(&header, &[]);
            let mut bytes = Vec::new();
            pack(
                &source,
                &mut bytes,
                SITE,
                "customer-self-hosted",
                &"b".repeat(40),
            )
            .unwrap();
            assert!(source.requests.borrow().is_empty());
            let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
            assert!(member(&mut archive, "files.jsonl").is_empty());
        }

        #[test]
        fn broken_encryption_sink_never_signals_a_completed_export() {
            struct BrokenSink;
            impl std::io::Write for BrokenSink {
                fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                    Err(std::io::ErrorKind::BrokenPipe.into())
                }
                fn flush(&mut self) -> std::io::Result<()> {
                    Err(std::io::ErrorKind::BrokenPipe.into())
                }
            }
            let snapshot = snapshot(&[file(FIRST, b"approved")]);
            let source = Input::new(&snapshot, &[]);
            assert!(source.write(BrokenSink).is_err());
            assert!(source.requests.borrow().is_empty());
        }

        #[test]
        fn filtered_database_output_packs_without_private_evidence_or_meeting_links() {
            let payload = b"approved";
            let mut proof = file(FIRST, payload);
            proof["kind"] = json!("material");
            proof["resource"] = json!(true);
            proof["exam"] = json!(false);
            proof["attendance_link"] = json!(false);
            proof["scanner_version"] = json!("internal-evidence");
            let source = snapshot(&[proof]);
            let facts = source
                .replace("\"captured_at\":", "\"pending\":false,\"captured_at\":")
                .replace(
                    COURSE,
                    "{\"delivery_type\":\"online\",\"venue\":\"https://room.invalid/secret\"}\n",
                );
            let mut input = Vec::new();
            super::super::snapshot(facts.as_bytes(), &mut input).unwrap();
            let mut bytes = Vec::new();
            Input::new(std::str::from_utf8(&input).unwrap(), &[payload])
                .write(&mut bytes)
                .unwrap();
            let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
            let course: Value =
                serde_json::from_slice(&member(&mut archive, "courses.jsonl")).unwrap();
            assert_eq!(course["venue"], "");
            let row: Value = serde_json::from_slice(&member(&mut archive, "files.jsonl")).unwrap();
            for key in [
                "scanner_version",
                "kind",
                "object_path",
                "resource",
                "attendance_link",
            ] {
                assert!(row.get(key).is_none());
            }
            assert_eq!(member(&mut archive, &format!("files/{FIRST}")), payload);
        }
    }
}
mod course_dao;
mod files_dao;
#[cfg(target_os = "linux")]
pub(super) mod host;
mod people_dao;
mod snapshot_dao;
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
    if arg == "--offboard-read" {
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
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn facts(meta: &str, course: &str, file: &str) -> String {
        let mut payload = String::new();
        for (name, _) in snapshot_dao::SECTIONS {
            payload.push_str(&format!("@{name}\n"));
            let row = match *name {
                "metadata" => meta,
                "courses" => course,
                "files" => file,
                _ => "",
            };
            if !row.is_empty() {
                payload.push_str(row);
                payload.push('\n');
            }
        }
        payload.push_str("@complete\n");
        payload
    }
    const VALID: &str = r#"{"edition":"customer-managed","pending":false}"#;
    #[test]
    fn export_requires_a_complete_snapshot_without_pending_deletions() {
        let valid = facts(VALID, "", "");
        for payload in [
            facts("", "", ""),
            facts(&VALID.replace("false", "true"), "", ""),
            facts(&format!("{VALID}\n{VALID}"), "", ""),
            valid.replace("@templates\n", ""),
            valid.replace("@complete\n", ""),
            valid.replace("@classes\n", "@classes\n{bad}\n"),
            format!("{valid}trailing\n"),
        ] {
            let mut out = vec![];
            assert!(snapshot(payload.as_bytes(), &mut out).is_err());
            assert!(!out.ends_with(b"@complete\n"));
        }
    }
    #[test]
    fn meeting_credentials_are_removed_onsite_venues_and_decimal_bytes_preserved() {
        let input = facts(
            VALID,
            r#"{"delivery_type":"online","venue":" HtTpS://meeting.example.invalid/token"}
{"delivery_type":"onsite","venue":"Raum 2"}"#,
            "",
        )
        .replace(
            "@completion\n",
            "@completion\n{\"amount\":123.450000000000001}\n",
        );
        let mut out = vec![];
        snapshot(input.as_bytes(), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(!text.contains("token"));
        assert!(!text.contains("pending"));
        assert!(text.contains("Raum 2"));
        assert!(text.contains("123.450000000000001"));
        assert!(text.ends_with("@complete\n"));
    }
    #[test]
    fn filter_strips_private_metadata_and_unlinked_files() {
        let id = "11111111-1111-4111-8111-111111111111";
        let mut proof = json!({"id":id,"document_id":id,"version":1,"object_path":format!("{id}/{id}/{id}"),"original_name":"proof.pdf","mime_type":"application/pdf","size_bytes":42,"sha256":"a".repeat(64),"scanner_version":"ClamAV test","kind":"material","scope":"personal","document_status":"clean","document_mime":"application/pdf","current_version":true,"owner_matches":true,"uploader_matches":true,"resource":false,"exam":false,"attendance_link":true});
        for field in [
            "attendance_link",
            "current_version",
            "owner_matches",
            "uploader_matches",
            "scanner_version",
            "document_mime",
        ] {
            let mut bad = proof.clone();
            bad[field] = if bad[field].is_boolean() {
                json!(false)
            } else {
                json!("unknown")
            };
            let mut out = vec![];
            write_file(bad.to_string().as_bytes(), "customer-managed", &mut out).unwrap();
            assert!(out.is_empty());
        }
        let mut out = vec![];
        write_file(proof.to_string().as_bytes(), "customer-managed", &mut out).unwrap();
        let file: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(file["original_name"], "proof.pdf");
        assert!(file.get("scanner_version").is_none());
        proof["object_path"] = json!("../another");
        assert!(write_file(proof.to_string().as_bytes(), "customer-managed", &mut out).is_err());
    }
}
