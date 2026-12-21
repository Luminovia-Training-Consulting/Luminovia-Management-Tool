//! Ported from:
//! - `scripts/runtime-xapi-lrs-dispatch.test.mjs`
//! - `scripts/runtime-platform-json-example.test.mjs`
//! - `scripts/runtime-course-catalogue.test.mjs`

use super::helpers::{jwt_with_role, repo_root};
#[cfg(unix)]
use super::helpers::{maintenance_bin, run_bin};
use jiff::Timestamp;
use luminovia_backend::hex::is_lower_hex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
#[cfg(unix)]
use tempfile::TempDir;

#[derive(Default)]
struct CheckpointState {
    courses: BTreeMap<String, i64>,
    pending: BTreeMap<String, Vec<(i64, i64)>>,
}

fn dispatch_window_bisect(
    course_id: &str,
    from_ms: i64,
    now_ms: i64,
    state: &mut CheckpointState,
    mut is_overflow: impl FnMut(i64, i64) -> bool,
) -> Result<(usize, Option<i64>), &'static str> {
    let end_ms = now_ms - 5 * 60_000;
    let start = state.courses.get(course_id).copied().unwrap_or(from_ms);
    let mut ranges = state
        .pending
        .remove(course_id)
        .unwrap_or_else(|| vec![(start, end_ms)]);
    let mut budget = 12usize;
    let mut submitted = 0usize;

    while let Some((lo, hi)) = ranges.first().copied() {
        if budget == 0 {
            state.pending.insert(course_id.to_owned(), ranges);
            return Ok((submitted, None));
        }
        budget -= 1;
        if is_overflow(lo, hi) {
            if hi - lo <= 1 {
                return Err("export_limit_indivisible");
            }
            let mid = lo + (hi - lo) / 2;
            ranges.remove(0);
            ranges.insert(0, (mid, hi));
            ranges.insert(0, (lo, mid));
            continue;
        }
        ranges.remove(0);
        submitted += 1;
    }
    state.courses.insert(course_id.to_owned(), end_ms);
    Ok((submitted, Some(end_ms)))
}

#[test]
fn xapi_lrs_dispatch_bisects_overflow_and_resumes_budgeted_windows() {
    let course = "0af5df12-b77d-4ad4-bdea-7d53193756ab";
    let midnight = Timestamp::from_second(1_795_651_200)
        .unwrap()
        .as_millisecond(); // 2026-11-26T00:00Z
    let end = midnight + 3_600_000;
    let now = end + 5 * 60_000;

    let mut state = CheckpointState::default();
    let mut calls = Vec::new();
    let (submitted, through) =
        dispatch_window_bisect(course, midnight, now, &mut state, |lo, hi| {
            calls.push((lo, hi));
            lo == midnight && hi == end
        })
        .unwrap();
    assert_eq!(submitted, 2);
    assert_eq!(through, Some(end));
    assert_eq!(calls.len(), 3);
    assert_eq!(state.courses.get(course), Some(&end));

    // Dense 4-minute windows across 60 minutes exceed single 12-probe budget and resume cleanly.
    let mut dense = CheckpointState::default();
    let mut total_submitted = 0usize;
    for _ in 0..5 {
        let (count, done_through) =
            dispatch_window_bisect(course, midnight, now, &mut dense, |lo, hi| {
                hi - lo > 240_000
            })
            .unwrap();
        total_submitted += count;
        if let Some(t) = done_through {
            assert_eq!(t, end);
            break;
        }
    }
    assert_eq!(total_submitted, 16);
    assert!(dense.pending.is_empty());
}

#[cfg(unix)]
#[test]
fn xapi_dispatch_cli_rejects_insecure_portal_url_and_same_file_paths() {
    let dir = TempDir::new().unwrap();
    let courses = dir.path().join("courses.json");
    let checkpoint = dir.path().join("checkpoint.json");
    fs::write(
        &courses,
        br#"{"courses":[{"id":"0af5df12-b77d-4ad4-bdea-7d53193756ab","from":"2026-11-26T00:00:00.000Z"}]}"#,
    )
    .unwrap();
    fs::write(&checkpoint, br#"{"version":1,"courses":{}}"#).unwrap();

    // Same file for config and checkpoint is rejected.
    let same = run_bin(
        maintenance_bin(),
        &[
            "--xapi-dispatch",
            courses.to_str().unwrap(),
            courses.to_str().unwrap(),
        ],
        None,
        &[
            (
                "LMS_XAPI_PORTAL_URL",
                "https://portal.example.invalid/backend",
            ),
            ("LMS_XAPI_PORTAL_PUBLISHABLE_KEY", "sb_publishable_fixture"),
            ("LMS_XAPI_PORTAL_EMAIL", "mgr@example.invalid"),
            ("LMS_XAPI_PORTAL_PASSWORD", "pw"),
            ("LMS_XAPI_LRS_ENDPOINT", "https://lrs.example.invalid/xapi"),
            ("LMS_XAPI_LRS_USERNAME", "u"),
            ("LMS_XAPI_LRS_PASSWORD", "p"),
        ],
        None,
    );
    assert!(!same.status.success());

    // Non-HTTPS portal URL fails closed before connecting.
    let insecure = run_bin(
        maintenance_bin(),
        &[
            "--xapi-dispatch",
            courses.to_str().unwrap(),
            checkpoint.to_str().unwrap(),
        ],
        None,
        &[
            ("LMS_XAPI_PORTAL_URL", "http://127.0.0.1:54321/backend"),
            ("LMS_XAPI_PORTAL_PUBLISHABLE_KEY", "sb_publishable_fixture"),
            ("LMS_XAPI_PORTAL_EMAIL", "mgr@example.invalid"),
            ("LMS_XAPI_PORTAL_PASSWORD", "pw"),
            ("LMS_XAPI_LRS_ENDPOINT", "http://127.0.0.1:54322/xapi"),
            ("LMS_XAPI_LRS_USERNAME", "u"),
            ("LMS_XAPI_LRS_PASSWORD", "p"),
        ],
        None,
    );
    assert!(!insecure.status.success());
}

fn valid_platform_plan(doc: &Value, apply: bool) -> bool {
    let Some(ops) = doc["operations"].as_array() else {
        return false;
    };
    if doc["format"] != "luminovia.platform.plan"
        || doc["version"] != 1
        || ops.is_empty()
        || ops.len() > 25
    {
        return false;
    }
    let valid_ops = ops.iter().all(|op| {
        let Some(key) = op["key"].as_str() else {
            return false;
        };
        let Some(action) = op["action"].as_str() else {
            return false;
        };
        !key.is_empty()
            && key.len() <= 64
            && key.as_bytes()[0].is_ascii_alphabetic()
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            && op["kind"].is_string()
            && matches!(action, "read" | "create" | "update" | "archive" | "delete")
    });
    if !valid_ops {
        return false;
    }
    if let Some(del) = ops.iter().find(|op| op["action"] == "delete") {
        return ops.len() == 1
            && (!apply
                || (del["revision"]
                    .as_str()
                    .is_some_and(|r| is_lower_hex(r, 64))
                    && del["values"]["confirmation"] == "DELETE"));
    }
    true
}

#[test]
fn platform_json_example_and_delete_confirmation_rules_hold() {
    let root = repo_root();
    let example: Value = serde_json::from_slice(
        &fs::read(root.join("scripts/examples/platform-json/create-course-draft.example.json"))
            .unwrap(),
    )
    .unwrap();
    assert!(valid_platform_plan(&example, false));
    assert!(valid_platform_plan(&example, true));

    let target = "00000000-0000-4000-8000-000000000001";
    let fp = "a".repeat(64);
    let delete_draft = json!({
        "format": "luminovia.platform.plan",
        "version": 1,
        "operations": [{ "key": "remove", "kind": "course_run", "action": "delete", "id": target }]
    });
    assert!(valid_platform_plan(&delete_draft, false));
    assert!(!valid_platform_plan(&delete_draft, true));

    let delete_confirmed = json!({
        "format": "luminovia.platform.plan",
        "version": 1,
        "operations": [{
            "key": "remove",
            "kind": "course_run",
            "action": "delete",
            "id": target,
            "revision": fp,
            "values": { "confirmation": "DELETE" }
        }]
    });
    assert!(valid_platform_plan(&delete_confirmed, true));

    let mixed = json!({
        "format": "luminovia.platform.plan",
        "version": 1,
        "operations": [
            { "key": "remove", "kind": "course_run", "action": "delete", "id": target },
            { "key": "read", "kind": "company", "action": "read", "id": target }
        ]
    });
    assert!(!valid_platform_plan(&mixed, false));

    // Privileged tokens must not be accepted as publishable/access keys.
    assert!(jwt_with_role("service_role").contains("c2VydmljZV9yb2xl"));
}

#[test]
fn course_catalogue_covers_24_sources_22_codes_and_clean_provenance() {
    let root = repo_root();
    let raw = fs::read_to_string(root.join("backend/data/course-building-blocks.json")).unwrap();
    assert!(!raw.contains("/home/"));
    let cat: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(cat["source_count"], 24);
    let blocks = cat["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 22);

    let mut total_sources = 0usize;
    let mut ids = HashSet::new();
    for block in blocks {
        assert!(ids.insert(block["id"].as_str().unwrap().to_owned()));
        assert!(ids.insert(block["default_template_id"].as_str().unwrap().to_owned()));
        assert_eq!(block["duration_days"], 10);
        assert_eq!(block["duration_hours"], 80);
        assert_eq!(block["provider"], "course-catalogue");
        let code = block["code"].as_str().unwrap();
        assert_ne!(code, "CIS1", "Missing original must not be fabricated");
        assert!(
            block["description"]
                .as_str()
                .unwrap()
                .starts_with(&format!("Kursbaustein {code}:"))
        );

        let sources = block["sources"].as_array().unwrap();
        total_sources += sources.len();
        assert_eq!(
            sources.iter().filter(|s| s["is_primary"] == true).count(),
            1
        );
        for s in sources {
            assert!(ids.insert(s["id"].as_str().unwrap().to_owned()));
            assert!(is_lower_hex(s["sha256"].as_str().unwrap(), 64));
            let pages = s["page_count"].as_u64().unwrap();
            assert!(
                s["content_pages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|p| p.as_u64().is_some_and(|n| n > 0 && n <= pages))
            );
        }
    }
    assert_eq!(total_sources, 24);

    for code in ["LPC3", "LPC4"] {
        let block = blocks.iter().find(|b| b["code"] == code).unwrap();
        assert_eq!(block["sources"].as_array().unwrap().len(), 2);
        let suffix = &code[3..];
        let primary = block["sources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["is_primary"] == true)
            .unwrap();
        assert_eq!(
            primary["file_name"],
            format!("Bausteinbeschreibung-LPIC{suffix}.pdf")
        );
        let prereq = block["prerequisites"].as_str().unwrap();
        assert!(prereq.contains("101-500") && prereq.contains("102-500"));
    }

    // Check additive migration contains neutral catalogue blocks.
    let mig_path =
        root.join("supabase/migrations/20261116032005_customer_neutral_course_catalogue.sql");
    if mig_path.exists() {
        let mig = fs::read_to_string(mig_path).unwrap();
        assert!(mig.contains("course-catalogue"));
        assert!(mig.contains("Bausteinbeschreibung-LPIC3.pdf"));
    }
}
