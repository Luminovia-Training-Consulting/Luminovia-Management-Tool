//! Unit tests ported from `scripts/runtime-security-scans.test.mjs`, plus git-archive extraction tests.

use super::security_inventory::{deno_npm_components, deployed_images, verify_edge_inventory};
use super::security_source_archive::{extract_git_archive, verify_snapshot};
use super::security_source_scan::secret_fixture_key;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

#[test]
fn source_scan_fixture_exceptions_follow_exact_bytes_and_path() {
    let match_key = |file: &str, content: &str, start: usize, end: usize| {
        secret_fixture_key(file, "fictional-example", content, start, end)
    };
    let original = match_key("tests/fixture.ts", "synthetic fixture\n", 1, 1).unwrap();
    assert_eq!(
        match_key("tests/fixture.ts", "\nsynthetic fixture\n", 2, 2).unwrap(),
        original
    );
    assert_ne!(
        match_key("tests/other.ts", "synthetic fixture\n", 1, 1).unwrap(),
        original
    );
    assert_ne!(
        match_key("tests/fixture.ts", "different value\n", 1, 1).unwrap(),
        original
    );
    assert_ne!(
        match_key("tests/fixture.ts", "synthetic fixture\nnew line\n", 1, 2).unwrap(),
        original
    );
    assert!(
        match_key("../outside.ts", "fictional", 1, 1)
            .unwrap_err()
            .to_string()
            .contains("finding path")
    );
    assert!(
        match_key("tests/fixture.ts", "fictional", 2, 2)
            .unwrap_err()
            .to_string()
            .contains("source span")
    );
}

#[test]
fn deployed_image_scan_rejects_mutable_omitted_and_duplicate_service_pins() {
    let image = format!("test/library:1.0@sha256:{}", "a".repeat(64));
    let pinned = format!("services:\n  web:\n    image: {image}\n");
    assert_eq!(deployed_images(&pinned).unwrap(), vec![image.clone()]);
    assert!(
        deployed_images("services:\n  web:\n    image: test/library:latest\n")
            .unwrap_err()
            .to_string()
            .contains("immutable")
    );
    assert!(
        deployed_images(&format!("{pinned}    image: {image}\n"))
            .unwrap_err()
            .to_string()
            .contains("inventory")
    );
    assert!(
        deployed_images(&format!("{pinned}  another:\n    build: .\n"))
            .unwrap_err()
            .to_string()
            .contains("separate scan")
    );
}

#[test]
fn edge_package_audit_includes_transitive_npm_dependencies_and_refuses_unsupported_inputs() {
    let lock = json!({
        "version": "5",
        "specifiers": { "npm:@example/edge@2.3.4": "2.3.4" },
        "npm": {
            "@example/edge@2.3.4": { "integrity": "sha512-AA==", "dependencies": ["fictional"] },
            "fictional@0.1.0": { "integrity": "sha512-BB==" }
        }
    });
    let purls: Vec<String> = deno_npm_components(&lock)
        .unwrap()
        .into_iter()
        .map(|c| c.purl)
        .collect();
    assert_eq!(
        purls,
        vec!["pkg:npm/%40example/edge@2.3.4", "pkg:npm/fictional@0.1.0"]
    );

    let mut with_jsr = lock.clone();
    with_jsr["jsr"] = json!({});
    assert!(
        deno_npm_components(&with_jsr)
            .unwrap_err()
            .to_string()
            .contains("Unsupported")
    );

    let mut bad_spec = lock.clone();
    bad_spec["specifiers"] = json!({ "npm:@example/edge@^2": "2.3.4" });
    assert!(
        deno_npm_components(&bad_spec)
            .unwrap_err()
            .to_string()
            .contains("exact npm version")
    );

    let mut empty_npm = lock;
    empty_npm["npm"] = json!({});
    assert!(
        deno_npm_components(&empty_npm)
            .unwrap_err()
            .to_string()
            .contains("exact npm version")
    );
}

#[test]
fn edge_vulnerability_reports_prove_every_locked_package_was_seen() {
    let bom = json!({ "components": [{ "name": "@example/data", "version": "1.2.3" }] });
    let full = json!({
        "Results": [{
            "Class": "lang-pkgs",
            "Type": "node-pkg",
            "Packages": [{ "Name": "@example/data", "Version": "1.2.3" }]
        }]
    });
    assert!(verify_edge_inventory(&bom, &full).unwrap().is_empty());
    assert!(
        verify_edge_inventory(&bom, &json!({ "Results": [] }))
            .unwrap_err()
            .to_string()
            .contains("omits")
    );
    assert!(
        verify_edge_inventory(&json!({ "components": [] }), &full)
            .unwrap_err()
            .to_string()
            .contains("Empty")
    );
}

#[test]
fn checked_in_compose_and_edge_manifests_pass_inventory_validation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let lines = super::security_inventory::run_inventory(root, &["images".to_owned()]).unwrap();
    assert!(!lines.is_empty());
    let sbom = super::security_inventory::run_inventory(root, &["edge-sbom".to_owned()]).unwrap();
    let bom: Value = serde_json::from_str(&sbom[0]).unwrap();
    assert!(!bom["components"].as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn extract_git_archive_and_verify_snapshot_handle_nested_and_long_paths() {
    let scratch = tempfile::Builder::new()
        .prefix("luminovia-git-archive-test-")
        .tempdir()
        .unwrap();
    let repo = scratch.path().join("repo");
    let dest = scratch.path().join("extracted");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&dest).unwrap();

    let run_git = |args: &[&str]| -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?} failed");
        String::from_utf8(out.stdout).unwrap()
    };
    run_git(&["init", "--quiet"]);
    run_git(&["config", "user.name", "Test"]);
    run_git(&["config", "user.email", "test@example.invalid"]);
    run_git(&["config", "core.autocrlf", "false"]);
    run_git(&["config", "core.eol", "lf"]);

    let long_dir = repo.join("a".repeat(60)).join("b".repeat(60));
    std::fs::create_dir_all(&long_dir).unwrap();
    std::fs::write(long_dir.join("nested-long-file.txt"), "hello world\n").unwrap();
    std::fs::write(repo.join("root.txt"), "root bytes\n").unwrap();

    run_git(&["add", "."]);
    run_git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--quiet",
        "-m",
        "fixture",
    ]);
    let rev = run_git(&["rev-parse", "HEAD"]).trim().to_owned();

    extract_git_archive(&repo, &rev, &dest).await.unwrap();
    verify_snapshot(&repo, &rev, &dest).await.unwrap();

    // Tampered extracted file must fail blob verification.
    std::fs::write(dest.join("root.txt"), "tampered\n").unwrap();
    assert!(
        verify_snapshot(&repo, &rev, &dest)
            .await
            .unwrap_err()
            .to_string()
            .contains("differs from its Git object")
    );
}
