use super::super::snapshot_dao::SECTIONS;
use super::pack;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{BufReader, Cursor, Read};
use zip::ZipArchive;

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
        "sha256": format!("{:x}", Sha256::digest(data)), "size_bytes": data.len()
    })
}

fn snapshot(files: &[Value]) -> String {
    let mut meta =
        json!({"installation_id":SITE,"edition":"customer-managed","release":"b".repeat(40)});
    let mut input = format!("{meta}\n");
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
    input.push_str("@complete\n@sealed\n");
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
    let mut input = snapshot(&files).into_bytes();
    for body in [first.as_slice(), second.as_slice()] {
        input.extend_from_slice(body);
        input.extend_from_slice(b"@ok\n");
    }
    let mut bytes = Vec::new();
    let mut requests = Vec::new();
    pack(
        BufReader::with_capacity(7, input.as_slice()),
        &mut bytes,
        &mut requests,
    )
    .unwrap();
    let mut lines = std::str::from_utf8(&requests)
        .unwrap()
        .split_inclusive('\n');
    for file in &files {
        assert_eq!(
            serde_json::from_str::<Value>(lines.next().unwrap()).unwrap(),
            json!({"object_path":file["object_path"], "size_bytes":file["size_bytes"]})
        );
    }
    assert_eq!(lines.next(), Some("@done\n"));
    assert!(lines.next().is_none());

    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(archive.len(), SECTIONS.len() + files.len());
    let meta: Value = serde_json::from_slice(&member(&mut archive, "metadata.json")).unwrap();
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
    let mut requests = Vec::new();
    assert!(pack(input.as_bytes(), std::io::sink(), &mut requests).is_err());
    assert!(requests.is_empty());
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
        valid.replace("@sealed\n", ""),
        valid.replace("@sealed\n", "@aborted\n"),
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
    for response in [
        "",
        "ab",
        "abc",
        "abc@ok",
        "abc@no\n",
        "abd@ok\n",
        "abcd@ok\n",
    ] {
        let input = format!("{header}{response}");
        let mut requests = Vec::new();
        assert!(pack(input.as_bytes(), std::io::sink(), &mut requests).is_err());
        let request: Value = serde_json::from_slice(&requests).unwrap();
        assert_eq!(request["object_path"], format!("{OWNER}/{DOC}/{FIRST}"));
    }
}

#[test]
fn empty_export_completes_but_bytes_after_last_response_fail() {
    let header = snapshot(&[]).replace("customer-managed", "customer-self-hosted");
    let mut bytes = Vec::new();
    let mut requests = Vec::new();
    pack(header.as_bytes(), &mut bytes, &mut requests).unwrap();
    assert_eq!(requests, b"@done\n");
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert!(member(&mut archive, "files.jsonl").is_empty());
    for trailing in [
        format!("{header}@ok\n"),
        format!("{}abc@ok\nextra", snapshot(&[file(FIRST, b"abc")])),
    ] {
        assert!(pack(trailing.as_bytes(), std::io::sink(), std::io::sink()).is_err());
    }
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
    let mut requests = Vec::new();
    assert!(pack(snapshot(&[]).as_bytes(), BrokenSink, &mut requests).is_err());
    assert!(requests.is_empty());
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
    let (header, facts) = source.split_once('\n').unwrap();
    let facts = facts
        .strip_suffix("@sealed\n")
        .unwrap()
        .replace("\"captured_at\":", "\"pending\":false,\"captured_at\":")
        .replace(
            COURSE,
            "{\"delivery_type\":\"online\",\"venue\":\"https://room.invalid/secret\"}\n",
        );
    let mut input = format!("{header}\n").into_bytes();
    super::super::snapshot(facts.as_bytes(), &mut input).unwrap();
    input.extend_from_slice(b"@sealed\n");
    input.extend_from_slice(payload);
    input.extend_from_slice(b"@ok\n");
    let mut bytes = Vec::new();
    pack(input.as_slice(), &mut bytes, std::io::sink()).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let course: Value = serde_json::from_slice(&member(&mut archive, "courses.jsonl")).unwrap();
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
