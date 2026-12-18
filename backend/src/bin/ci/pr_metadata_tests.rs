//! Unit and HTTP mock tests ported from `scripts/runtime-pr-metadata.test.mjs`.

use super::github::{REPOSITORY, ReqwestGitHubClient};
use super::pr_metadata::{
    MetadataContext, MetadataEnv, PrMetadataResult, run_with, validate_pull_request_metadata,
};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn load_catalogue() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/labels.json");
    let raw = std::fs::read_to_string(path).unwrap();
    serde_json::from_str(&raw).unwrap()
}

fn labels_json(names: &[&str]) -> Value {
    Value::Array(names.iter().map(|n| json!({ "name": n })).collect())
}

fn pr_event(names: &[&str]) -> Value {
    json!({
        "number": 23,
        "repository": { "full_name": REPOSITORY },
        "pull_request": {
            "number": 23,
            "base": { "ref": "main", "repo": { "full_name": REPOSITORY } },
            "head": { "sha": "a".repeat(40) },
            "labels": labels_json(names),
        }
    })
}

fn pr_ctx<'a>() -> MetadataContext<'a> {
    MetadataContext {
        event_name: Some("pull_request"),
        repository: Some(REPOSITORY),
        git_ref: None,
        live_pull_request: None,
    }
}

#[test]
fn pr_metadata_accepts_one_type_risk_multiple_areas_and_optional_labels() {
    let catalogue = load_catalogue();
    let ev = pr_event(&[
        "type:docs",
        "area:github",
        "area:devops",
        "risk:low",
        "help wanted",
    ]);
    let res = validate_pull_request_metadata(&ev, &catalogue, &pr_ctx()).unwrap();
    assert_eq!(
        res,
        PrMetadataResult {
            number: 23,
            head_sha: "a".repeat(40),
            pr_type: "type:docs".to_owned(),
            risk: "risk:low".to_owned(),
            areas: vec!["area:devops".to_owned(), "area:github".to_owned()],
        }
    );
}

#[test]
fn every_missing_category_fails_and_duplicate_type_or_risk_fails() {
    let catalogue = load_catalogue();
    for names in [
        vec!["area:github", "risk:low"],
        vec!["type:docs", "area:github"],
        vec!["type:docs", "risk:low"],
        vec!["type:docs", "type:fix", "area:github", "risk:low"],
        vec!["type:docs", "area:github", "risk:low", "risk:high"],
    ] {
        assert!(validate_pull_request_metadata(&pr_event(&names), &catalogue, &pr_ctx()).is_err());
    }
}

#[test]
fn merge_hold_blocks_automatic_and_manual_checks_until_removed() {
    let catalogue = load_catalogue();
    let mut held = pr_event(&["type:docs", "area:github", "risk:low", "merge:hold"]);
    let err = validate_pull_request_metadata(&held, &catalogue, &pr_ctx()).unwrap_err();
    assert!(err.to_string().contains("paused by merge:hold"));

    let manual = json!({
        "repository": { "full_name": REPOSITORY },
        "inputs": { "pull_request_number": "23" },
    });
    let live_held = held["pull_request"].clone();
    let manual_ctx = MetadataContext {
        event_name: Some("workflow_dispatch"),
        repository: Some(REPOSITORY),
        git_ref: Some("refs/heads/main"),
        live_pull_request: Some(&live_held),
    };
    let err = validate_pull_request_metadata(&manual, &catalogue, &manual_ctx).unwrap_err();
    assert!(err.to_string().contains("paused by merge:hold"));

    held["pull_request"]["labels"] = labels_json(&["type:docs", "area:github", "risk:low"]);
    let live_ok = held["pull_request"].clone();
    let manual_ok = MetadataContext {
        live_pull_request: Some(&live_ok),
        ..manual_ctx
    };
    let res = validate_pull_request_metadata(&manual, &catalogue, &manual_ok).unwrap();
    assert_eq!(res.head_sha, "a".repeat(40));
}

#[test]
fn unknown_prefixed_labels_fail_and_current_catalogue_areas_are_accepted() {
    let catalogue = load_catalogue();
    for name in ["type:typo", "risk:negligible", "area:unknown"] {
        let ev = pr_event(&["type:docs", "area:github", "risk:low", name]);
        let err = validate_pull_request_metadata(&ev, &catalogue, &pr_ctx()).unwrap_err();
        assert!(err.to_string().contains("catalogue"));
    }

    let areas = [
        "area:api",
        "area:security",
        "area:performance",
        "area:accessibility",
        "area:design",
    ];
    let mut all_names = vec!["type:fix", "risk:high"];
    all_names.extend_from_slice(&areas);
    let snapshot = pr_event(&all_names);
    let mut sorted_areas: Vec<String> = areas.iter().map(|s| (*s).to_owned()).collect();
    sorted_areas.sort();
    assert_eq!(
        validate_pull_request_metadata(&snapshot, &catalogue, &pr_ctx())
            .unwrap()
            .areas,
        sorted_areas
    );

    let obsolete = Value::Array(
        catalogue
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| {
                !areas.contains(&entry.get("name").and_then(Value::as_str).unwrap_or(""))
            })
            .cloned()
            .collect(),
    );
    let err = validate_pull_request_metadata(&snapshot, &obsolete, &pr_ctx()).unwrap_err();
    assert!(err.to_string().contains("catalogue"));
}

#[test]
fn manual_main_checks_validate_closed_temporary_base_and_reject_bad_inputs() {
    let catalogue = load_catalogue();
    let payload = json!({
        "repository": { "full_name": REPOSITORY },
        "inputs": { "pull_request_number": "23" },
    });
    let mut live = pr_event(&["type:tests", "area:testing", "risk:low"])["pull_request"].clone();
    live["state"] = json!("closed");
    live["base"]["ref"] = json!("codex/owned-temporary-fixture");
    let manual = MetadataContext {
        event_name: Some("workflow_dispatch"),
        repository: Some(REPOSITORY),
        git_ref: Some("refs/heads/main"),
        live_pull_request: Some(&live),
    };
    assert_eq!(
        validate_pull_request_metadata(&payload, &catalogue, &manual)
            .unwrap()
            .number,
        23
    );

    for bad in [
        json!("0"),
        json!("-1"),
        json!("1.5"),
        json!(" 23"),
        json!("23 "),
        json!("023"),
        json!("23/labels"),
        json!("9007199254740992"),
        json!(23),
    ] {
        let mut bad_payload = payload.clone();
        bad_payload["inputs"]["pull_request_number"] = bad;
        assert!(validate_pull_request_metadata(&bad_payload, &catalogue, &manual).is_err());
    }
    for bad_ref in [None, Some("refs/heads/contributor"), Some("refs/tags/main")] {
        let ctx = MetadataContext {
            git_ref: bad_ref,
            ..manual
        };
        assert!(validate_pull_request_metadata(&payload, &catalogue, &ctx).is_err());
    }
    assert!(
        validate_pull_request_metadata(
            &payload,
            &catalogue,
            &MetadataContext {
                live_pull_request: None,
                ..manual
            }
        )
        .is_err()
    );
    let mut wrong_live = live.clone();
    wrong_live["number"] = json!(24);
    assert!(
        validate_pull_request_metadata(
            &payload,
            &catalogue,
            &MetadataContext {
                live_pull_request: Some(&wrong_live),
                ..manual
            }
        )
        .is_err()
    );
}

#[test]
fn live_labels_are_authoritative_and_changed_head_rejects_stale_events() {
    let catalogue = load_catalogue();
    let snapshot = pr_event(&["type:docs", "area:github", "risk:low"]);
    let mut live = snapshot["pull_request"].clone();
    live["labels"] = labels_json(&["type:fix", "area:auth", "risk:high"]);
    assert_eq!(
        validate_pull_request_metadata(
            &snapshot,
            &catalogue,
            &MetadataContext {
                live_pull_request: Some(&live),
                ..pr_ctx()
            }
        )
        .unwrap()
        .pr_type,
        "type:fix"
    );

    live["labels"] = labels_json(&["type:fix", "area:auth"]);
    assert!(
        validate_pull_request_metadata(
            &snapshot,
            &catalogue,
            &MetadataContext {
                live_pull_request: Some(&live),
                ..pr_ctx()
            }
        )
        .is_err()
    );

    live["labels"] = labels_json(&["type:fix", "area:auth", "risk:high"]);
    live["head"]["sha"] = json!("b".repeat(40));
    let err = validate_pull_request_metadata(
        &snapshot,
        &catalogue,
        &MetadataContext {
            live_pull_request: Some(&live),
            ..pr_ctx()
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("has changed"));
}

#[test]
fn foreign_malformed_and_non_pr_identities_and_catalogues_fail_closed() {
    let catalogue = load_catalogue();
    type EventMutator = Box<dyn Fn(&mut Value)>;
    let mutations: Vec<EventMutator> = vec![
        Box::new(|v| v["number"] = json!("23")),
        Box::new(|v| v["number"] = json!(-1)),
        Box::new(|v| v["pull_request"]["number"] = json!(24)),
        Box::new(|v| v["repository"]["full_name"] = json!("other/project")),
        Box::new(|v| v["pull_request"]["base"]["repo"]["full_name"] = json!("other/project")),
        Box::new(|v| v["pull_request"]["base"]["ref"] = json!("contributor-branch")),
        Box::new(|v| v["pull_request"]["head"]["sha"] = json!("not-a-commit")),
        Box::new(|v| {
            v.as_object_mut().unwrap().remove("pull_request");
        }),
        Box::new(|v| v["pull_request"]["labels"] = Value::Null),
        Box::new(|v| {
            v["pull_request"]["labels"]
                .as_array_mut()
                .unwrap()
                .push(json!({}))
        }),
    ];
    for mutate in mutations {
        let mut ev = pr_event(&["type:docs", "area:github", "risk:low"]);
        mutate(&mut ev);
        assert!(validate_pull_request_metadata(&ev, &catalogue, &pr_ctx()).is_err());
    }
    let valid_ev = pr_event(&["type:docs", "area:github", "risk:low"]);
    for event_name in [Some("push"), Some("pull_request_target"), None] {
        let ctx = MetadataContext {
            event_name,
            ..pr_ctx()
        };
        assert!(validate_pull_request_metadata(&valid_ev, &catalogue, &ctx).is_err());
    }
    assert!(
        validate_pull_request_metadata(
            &valid_ev,
            &catalogue,
            &MetadataContext {
                repository: Some("other/project"),
                ..pr_ctx()
            }
        )
        .is_err()
    );

    let mut duplicate_cat = catalogue.as_array().unwrap().clone();
    duplicate_cat.push(duplicate_cat[0].clone());
    for bad_cat in [
        Value::Null,
        json!([]),
        json!([{}]),
        Value::Array(duplicate_cat),
    ] {
        assert!(validate_pull_request_metadata(&valid_ev, &bad_cat, &pr_ctx()).is_err());
    }

    for bad_labels in [
        json!(["type:docs"]),
        json!([{"name": "type:docs"}, {"name": "type:docs"}]),
    ] {
        let mut ev = pr_event(&["type:docs", "area:github", "risk:low"]);
        ev["pull_request"]["labels"] = bad_labels;
        assert!(validate_pull_request_metadata(&ev, &catalogue, &pr_ctx()).is_err());
    }
}

#[tokio::test(flavor = "current_thread")]
async fn manual_run_fetches_only_canonical_pr_and_rejects_bad_inputs_before_fetching() {
    let catalogue = load_catalogue();
    let dir = tempfile::Builder::new()
        .prefix("luminovia-pr-metadata-api-")
        .tempdir()
        .unwrap();
    let event_path = dir.path().join("event.json");

    let payload = json!({
        "repository": { "full_name": REPOSITORY, "url": "https://hostile.invalid" },
        "inputs": { "pull_request_number": "23" },
    });
    std::fs::write(&event_path, payload.to_string()).unwrap();

    let pr_ok = pr_event(&["type:docs", "area:github", "risk:low"])["pull_request"].clone();
    let mut pr_wrong = pr_ok.clone();
    pr_wrong["number"] = json!(24);

    let response_body = Arc::new(Mutex::new(pr_ok.to_string()));
    let recorded_paths = Arc::new(Mutex::new(Vec::<String>::new()));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn({
        let response_body = Arc::clone(&response_body);
        let recorded_paths = Arc::clone(&recorded_paths);
        async move {
            for _ in 0..2 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut raw = Vec::new();
                while !raw.ends_with(b"\r\n\r\n") {
                    let b = socket.read_u8().await.unwrap();
                    raw.push(b);
                }
                let req_text = String::from_utf8(raw).unwrap();
                assert!(
                    req_text
                        .to_ascii_lowercase()
                        .contains("authorization: bearer fictional-read-token")
                );
                let path = req_text
                    .lines()
                    .next()
                    .unwrap()
                    .split_whitespace()
                    .nth(1)
                    .unwrap()
                    .to_owned();
                recorded_paths.lock().unwrap().push(path);
                let body = response_body.lock().unwrap().clone();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                socket.write_all(resp.as_bytes()).await.unwrap();
                let _ = socket.shutdown().await;
            }
        }
    });

    let client = ReqwestGitHubClient::new_for_test(
        &origin,
        "fictional-read-token",
        Duration::from_secs(5),
        false,
        "Unable to read metadata",
    )
    .unwrap();
    let env = MetadataEnv {
        event_path: Some(event_path.to_string_lossy().into_owned()),
        event_name: Some("workflow_dispatch".to_owned()),
        repository: Some(REPOSITORY.to_owned()),
        git_ref: Some("refs/heads/main".to_owned()),
        github_actions: Some("true".to_owned()),
        gh_token: Some("fictional-read-token".to_owned()),
    };

    let valid = run_with(&env, &catalogue, Some(&client)).await.unwrap();
    assert_eq!(valid.head_sha, "a".repeat(40));
    assert_eq!(
        recorded_paths.lock().unwrap().as_slice(),
        &[format!("/repos/{REPOSITORY}/pulls/23")]
    );

    *response_body.lock().unwrap() = pr_wrong.to_string();
    assert!(run_with(&env, &catalogue, Some(&client)).await.is_err());

    let mut invalid_payload = payload.clone();
    invalid_payload["inputs"]["pull_request_number"] = json!("23/../../secrets");
    std::fs::write(&event_path, invalid_payload.to_string()).unwrap();
    assert!(run_with(&env, &catalogue, Some(&client)).await.is_err());
    // Invalid input was rejected before making a 3rd request.
    assert_eq!(recorded_paths.lock().unwrap().len(), 2);

    drop(server);
}

#[test]
fn metadata_workflow_only_executes_trusted_base_code_with_read_only_permissions() {
    let wf_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows/pr-metadata.yml");
    let source = std::fs::read_to_string(wf_path).unwrap();
    assert!(source.contains("name: PR metadata"));
    assert!(source.contains("branches: [main]"));
    assert!(source.contains("ref: refs/heads/main"));
    assert!(source.contains(&format!("repository: {REPOSITORY}")));
    assert!(source.contains("workflow_dispatch:"));
    assert!(source.contains("github.event.pull_request.state == 'open'"));
    assert!(source.contains("github.ref == 'refs/heads/main'"));
    assert!(source.contains("inputs.pull_request_number"));
    for forbidden in [
        "pull_request_target:",
        "npm ",
        "contents: write",
        "pull-requests: write",
        "secrets.",
        "pull_request.head",
    ] {
        assert!(!source.contains(forbidden), "{forbidden}");
    }
}
