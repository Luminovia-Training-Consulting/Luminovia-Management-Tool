//! Browser evidence validation, snapshot filtering, QA memory checks, and bounded concurrency.
//!
//! Ported from:
//! - `scripts/testing/browser-evidence.mjs`
//! - `scripts/testing/run-bounded.mjs`
//! - `scripts/runtime-snapshot.mjs`
//! - `scripts/runtime-qa-memory.mjs`

use super::runtime_test_phase::RuntimePhase;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

pub const BROWSER_PROJECT_NAMES: [&str; 2] = ["desktop-chromium", "mobile-chromium"];

/// Selects one CI browser lane or both local lanes.
pub fn browser_project_selection(
    value: Option<&str>,
    phase: RuntimePhase,
) -> Result<Vec<String>, String> {
    let Some(val) = value.filter(|v| !v.is_empty()) else {
        return Ok(BROWSER_PROJECT_NAMES
            .iter()
            .map(|&s| s.to_owned())
            .collect());
    };
    if phase != RuntimePhase::Browser {
        return Err("A browser lane is only allowed in the explicit browser phase.".to_owned());
    }
    if !BROWSER_PROJECT_NAMES.contains(&val) {
        return Err("Unknown isolated browser project.".to_owned());
    }
    Ok(vec![val.to_owned()])
}

struct BrowserCase<'a> {
    key: String,
    file: String,
    title: String,
    project: String,
    spec_ok: bool,
    test: &'a Value,
}

fn normalize_relative_spec(root_dir: &str, spec_file: &str) -> String {
    let spec_path = Path::new(spec_file);
    let rel = if spec_path.is_absolute() {
        let root_path = Path::new(root_dir);
        spec_path
            .strip_prefix(root_path)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| spec_file.to_owned())
    } else {
        spec_file.to_owned()
    };
    rel.replace('\\', "/")
}

fn collect_cases<'a>(
    report: &'a Value,
    allow_errors: bool,
) -> Result<Vec<BrowserCase<'a>>, String> {
    let suites = report
        .get("suites")
        .and_then(Value::as_array)
        .ok_or_else(|| "Browser report is missing suites.".to_owned())?;
    if !allow_errors {
        let errs = report
            .get("errors")
            .and_then(Value::as_array)
            .ok_or_else(|| "Browser discovery/execution had errors.".to_owned())?;
        if !errs.is_empty() {
            return Err("Browser discovery/execution had errors.".to_owned());
        }
    }
    let root_dir = report
        .get("config")
        .and_then(|c| c.get("rootDir"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut found = Vec::new();
    let mut parents = Vec::new();

    fn walk<'a>(
        suites: &'a [Value],
        root_dir: &str,
        parents: &mut Vec<String>,
        found: &mut Vec<BrowserCase<'a>>,
    ) -> Result<(), String> {
        for suite in suites {
            if let Some(specs) = suite.get("specs").and_then(Value::as_array) {
                for spec in specs {
                    let raw_file = spec
                        .get("file")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "Browser spec missing file.".to_owned())?;
                    let file = normalize_relative_spec(root_dir, raw_file);
                    let spec_title = spec.get("title").and_then(Value::as_str).unwrap_or("");
                    let spec_ok = spec.get("ok").and_then(Value::as_bool).unwrap_or(false);
                    let tests = spec
                        .get("tests")
                        .and_then(Value::as_array)
                        .ok_or_else(|| "Browser spec missing tests.".to_owned())?;
                    let mut title_parts = parents.clone();
                    title_parts.push(spec_title.to_owned());
                    let title = title_parts.join(" > ");
                    for test in tests {
                        let project = test
                            .get("projectName")
                            .and_then(Value::as_str)
                            .ok_or_else(|| "Browser test missing projectName.".to_owned())?
                            .to_owned();
                        let key = serde_json::to_string(&(&file, &title, &project))
                            .map_err(|e| e.to_string())?;
                        found.push(BrowserCase {
                            key,
                            file: file.clone(),
                            title: title.clone(),
                            project,
                            spec_ok,
                            test,
                        });
                    }
                }
            }
            if let Some(nested) = suite.get("suites").and_then(Value::as_array) {
                let suite_title = suite
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                parents.push(suite_title);
                walk(nested, root_dir, parents, found)?;
                parents.pop();
            }
        }
        Ok(())
    }

    walk(suites, root_dir, &mut parents, &mut found)?;
    if found.is_empty() {
        return Err("No browser workflows were discovered.".to_owned());
    }
    let unique: HashSet<&str> = found.iter().map(|c| c.key.as_str()).collect();
    if unique.len() != found.len() {
        return Err("Duplicate browser workflows cannot establish complete acceptance.".to_owned());
    }
    Ok(found)
}

/// Validates a Playwright `--list` report against expected spec files and projects.
pub fn browser_plan(
    report: &Value,
    files: &[String],
    projects: &[String],
) -> Result<Vec<String>, String> {
    if files.is_empty() || projects.is_empty() {
        return Err("An expected browser inventory is required.".to_owned());
    }
    let discovered = collect_cases(report, false)?;
    let discovered_projects: BTreeSet<&str> =
        discovered.iter().map(|c| c.project.as_str()).collect();
    let expected_projects: BTreeSet<&str> = projects.iter().map(String::as_str).collect();
    if discovered_projects != expected_projects {
        return Err(
            "Browser projects differ from the required desktop/mobile inventory.".to_owned(),
        );
    }
    for item in &discovered {
        if !files.iter().any(|f| f == &item.file) {
            return Err(format!("Unexpected browser file: {}", item.file));
        }
        if !projects.iter().any(|p| p == &item.project) {
            return Err(format!("Unexpected browser project: {}", item.project));
        }
        if item.test.get("expectedStatus").and_then(Value::as_str) != Some("passed") {
            return Err(format!("Disabled/expected-failing workflow: {}", item.key));
        }
    }
    for project in projects {
        for file in files {
            if !discovered
                .iter()
                .any(|item| &item.project == project && &item.file == file)
            {
                return Err(format!(
                    "Missing discovered browser workflow: {project}/{file}"
                ));
            }
        }
    }
    let mut keys: Vec<String> = discovered.into_iter().map(|c| c.key).collect();
    keys.sort();
    Ok(keys)
}

/// Validates full browser acceptance and returns credential-free summary JSON.
pub fn browser_acceptance(report: &Value, planned: &[String]) -> Result<Value, String> {
    let executed = collect_cases(report, false)?;
    let mut executed_keys: Vec<String> = executed.iter().map(|c| c.key.clone()).collect();
    executed_keys.sort();
    if executed_keys != planned {
        return Err("Executed browser workflows differ from discovery.".to_owned());
    }
    let stats = report
        .get("stats")
        .ok_or_else(|| "Browser report missing stats.".to_owned())?;
    if stats.get("expected").and_then(Value::as_u64) != Some(planned.len() as u64) {
        return Err("Not every planned workflow passed.".to_owned());
    }
    for status in ["unexpected", "flaky", "skipped"] {
        if stats.get(status).and_then(Value::as_u64) != Some(0) {
            return Err(format!("Browser {status} workflows are not accepted."));
        }
    }

    let mut workflows = Vec::with_capacity(executed.len());
    for item in &executed {
        if !item.spec_ok {
            return Err(format!("Failed browser spec: {}", item.key));
        }
        if item.test.get("expectedStatus").and_then(Value::as_str) != Some("passed") {
            return Err(format!("Expected-failure/disabled workflow: {}", item.key));
        }
        if item.test.get("status").and_then(Value::as_str) != Some("expected") {
            return Err(format!("Incomplete browser workflow: {}", item.key));
        }
        let results = item
            .test
            .get("results")
            .and_then(Value::as_array)
            .filter(|r| r.len() == 1)
            .ok_or_else(|| format!("Retried/unexecuted browser workflow: {}", item.key))?;
        let result = &results[0];
        if result.get("retry").and_then(Value::as_u64) != Some(0) {
            return Err(format!("Retried browser workflow: {}", item.key));
        }
        if result.get("status").and_then(Value::as_str) != Some("passed") {
            return Err(format!("Browser workflow did not pass: {}", item.key));
        }
        if result
            .get("errors")
            .and_then(Value::as_array)
            .is_none_or(|e| !e.is_empty())
        {
            return Err(format!("Browser workflow reported errors: {}", item.key));
        }
        workflows.push(json!({
            "file": item.file,
            "title": item.title,
            "project": item.project,
            "status": "passed",
            "durationMs": result.get("duration").cloned().unwrap_or_else(|| json!(0)),
        }));
    }

    Ok(json!({
        "status": "passed",
        "passed": executed.len(),
        "skipped": 0,
        "retries": 0,
        "durationMs": stats.get("duration").cloned().unwrap_or_else(|| json!(0)),
        "workflows": workflows,
    }))
}

/// Summarizes browser failure counts without leaking error payloads or stdout.
pub fn browser_failure(report: &Value) -> Result<Value, String> {
    let executed = collect_cases(report, true)?;
    let mut passed_count = 0usize;
    let mut failed_count = 0usize;
    let mut skipped_count = 0usize;
    let mut retries = 0usize;
    let mut workflows = Vec::with_capacity(executed.len());

    for item in &executed {
        let results = item
            .test
            .get("results")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let first = results.first();
        let passed = item.test.get("expectedStatus").and_then(Value::as_str) == Some("passed")
            && item.test.get("status").and_then(Value::as_str) == Some("expected")
            && results.len() == 1
            && first.and_then(|r| r.get("retry")).and_then(Value::as_u64) == Some(0)
            && first.and_then(|r| r.get("status")).and_then(Value::as_str) == Some("passed")
            && first
                .and_then(|r| r.get("errors"))
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty);

        let status = if passed {
            passed_count += 1;
            "passed"
        } else if item.test.get("status").and_then(Value::as_str) == Some("skipped") {
            skipped_count += 1;
            "skipped"
        } else {
            failed_count += 1;
            "failed"
        };

        retries += results
            .iter()
            .filter(|r| r.get("retry").and_then(Value::as_u64).unwrap_or(0) > 0)
            .count();
        let duration_ms: f64 = results
            .iter()
            .filter_map(|r| r.get("duration").and_then(Value::as_f64))
            .sum();

        workflows.push(json!({
            "file": item.file,
            "title": item.title,
            "project": item.project,
            "status": status,
            "attempts": results.len(),
            "durationMs": duration_ms,
        }));
    }

    let errors_len = report
        .get("errors")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    let stats = report.get("stats");
    Ok(json!({
        "status": "failed",
        "passed": passed_count,
        "failed": failed_count,
        "skipped": skipped_count,
        "flaky": stats.and_then(|s| s.get("flaky")).cloned().unwrap_or_else(|| json!(0)),
        "retries": retries,
        "errors": errors_len,
        "durationMs": stats.and_then(|s| s.get("duration")).cloned().unwrap_or_else(|| json!(0)),
        "workflows": workflows,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report() -> Value {
        json!({
            "config": {
                "rootDir": "/fixture/tests/e2e",
                "projects": [{"name": "desktop-chromium"}, {"name": "mobile-chromium"}],
            },
            "errors": [],
            "suites": [
                {
                    "title": "workflow.spec.ts",
                    "specs": [
                        {
                            "file": "workflow.spec.ts",
                            "title": "works",
                            "ok": true,
                            "tests": [
                                {
                                    "projectName": "desktop-chromium",
                                    "expectedStatus": "passed",
                                    "status": "expected",
                                    "results": [{"status": "passed", "retry": 0, "duration": 5, "errors": [], "stdout": [{"text": "secret-token"}]}]
                                },
                                {
                                    "projectName": "mobile-chromium",
                                    "expectedStatus": "passed",
                                    "status": "expected",
                                    "results": [{"status": "passed", "retry": 0, "duration": 7, "errors": []}]
                                }
                            ]
                        }
                    ]
                }
            ],
            "stats": {"expected": 2, "unexpected": 0, "flaky": 0, "skipped": 0, "duration": 12}
        })
    }

    #[test]
    fn browser_project_selection_enforces_browser_phase() {
        assert_eq!(
            browser_project_selection(None, RuntimePhase::All).unwrap(),
            vec!["desktop-chromium", "mobile-chromium"]
        );
        assert!(browser_project_selection(Some("desktop-chromium"), RuntimePhase::System).is_err());
        assert!(browser_project_selection(Some("webkit"), RuntimePhase::Browser).is_err());
        assert_eq!(
            browser_project_selection(Some("mobile-chromium"), RuntimePhase::Browser).unwrap(),
            vec!["mobile-chromium"]
        );
    }

    #[test]
    fn browser_plan_acceptance_and_failure_enforce_complete_truth() {
        let report = sample_report();
        let files = vec!["workflow.spec.ts".to_owned()];
        let projects = vec!["desktop-chromium".to_owned(), "mobile-chromium".to_owned()];
        let plan = browser_plan(&report, &files, &projects).unwrap();
        assert_eq!(plan.len(), 2);

        let accepted = browser_acceptance(&report, &plan).unwrap();
        assert_eq!(accepted["passed"], 2);
        assert!(!accepted.to_string().contains("secret-token"));

        let mut skipped = sample_report();
        skipped["stats"]["skipped"] = json!(1);
        assert!(browser_acceptance(&skipped, &plan).is_err());

        let mut retried = sample_report();
        retried["suites"][0]["specs"][0]["tests"][0]["results"][0]["retry"] = json!(1);
        assert!(browser_acceptance(&retried, &plan).is_err());

        let mut failed = sample_report();
        failed["suites"][0]["specs"][0]["tests"][0]["status"] = json!("unexpected");
        failed["suites"][0]["specs"][0]["tests"][0]["results"][0]["status"] = json!("failed");
        failed["suites"][0]["specs"][0]["tests"][0]["results"][0]["errors"] =
            json!([{"message": "private-error"}]);
        let summary = browser_failure(&failed).unwrap();
        assert_eq!(summary["passed"], 1);
        assert_eq!(summary["failed"], 1);
        assert!(!summary.to_string().contains("private-error"));
    }
}
