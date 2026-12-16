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
