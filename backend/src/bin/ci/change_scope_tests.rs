//! Unit tests ported from `scripts/runtime-ci-change-scope.test.mjs`.

use super::CiError;
use super::change_scope::{
    ScopeDecision, ScopeGit, ScopeInputs, ScopeProfile, classify_change_paths,
    detect_change_scope_with, write_change_scope_with,
};
use super::github::REPOSITORY;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub fn head_sha() -> String {
    "a".repeat(40)
}
pub fn base_sha() -> String {
    "b".repeat(40)
}
pub fn contrib_sha() -> String {
    "c".repeat(40)
}

fn abs_event_path() -> String {
    if cfg!(windows) {
        "C:\\fictional\\github-event.json".to_owned()
    } else {
        "/fictional/github-event.json".to_owned()
    }
}

pub fn draft_payload(draft: bool, action: &str) -> Value {
    json!({
        "action": action,
        "number": 34,
        "repository": { "full_name": REPOSITORY },
        "pull_request": {
            "number": 34,
            "state": "open",
            "draft": draft,
            "base": { "sha": base_sha(), "ref": "main", "repo": { "full_name": REPOSITORY } },
            "head": { "sha": contrib_sha() },
        }
    })
}

pub fn draft_inputs() -> ScopeInputs {
    ScopeInputs {
        event_name: Some("pull_request".to_owned()),
        expected_sha: Some(head_sha()),
        expected_repository: Some(REPOSITORY.to_owned()),
        expected_ref: Some("refs/pull/34/merge".to_owned()),
        event_path: Some(abs_event_path()),
    }
}

#[derive(Clone)]
pub struct MergeGitFixture {
    pub checkout: String,
    pub parents: String,
    pub diff: String,
    pub fail_at: Option<usize>,
    pub calls: Rc<RefCell<Vec<Vec<String>>>>,
}

impl MergeGitFixture {
    pub fn new() -> Self {
        let head = head_sha();
        let base = base_sha();
        let contrib = contrib_sha();
        Self {
            checkout: head.clone(),
            parents: format!("{head} {base} {contrib}\n"),
            diff: "frontend/app/pages/help.vue\0".to_owned(),
            fail_at: None,
            calls: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub async fn call(&self, args: &[&str]) -> Result<String, CiError> {
        let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        self.calls.borrow_mut().push(owned);
        let step = self.calls.borrow().len();
        if self.fail_at == Some(step) {
            return Err(CiError::Git("Fictional Git error".to_owned()));
        }
        if args.first() == Some(&"rev-parse") {
            return Ok(format!("{}\n", self.checkout));
        }
        if args.first() == Some(&"rev-list") {
            return Ok(self.parents.clone());
        }
        assert_eq!(
            args,
            &[
                "diff",
                "--name-only",
                "--no-renames",
                "-z",
                base_sha().as_str(),
                head_sha().as_str(),
                "--",
            ]
        );
        Ok(self.diff.clone())
    }
}

impl ScopeGit for MergeGitFixture {
    async fn run(&self, args: &[&str]) -> Result<String, CiError> {
        self.call(args).await
    }
}

pub struct PanicGit(pub &'static str);

impl ScopeGit for PanicGit {
    async fn run(&self, _args: &[&str]) -> Result<String, CiError> {
        panic!("{}", self.0);
    }
}

#[test]
fn only_known_documentation_and_contribution_templates_use_docs_profile() {
    for path in [
        "README.md",
        "CONTRIBUTING.md",
        "SECURITY.md",
        "CHANGELOG.md",
        "ROADMAP.md",
        "LICENSE",
        "PRODUCT.md",
        "FEATURES.md",
        "docs/FEATURES.md",
        "docs/design-qa.md",
        "DEVELOPMENT.md",
        "GUIDE.md",
        "OPERATIONS.md",
        "API_REFERENCE.md",
        "PRODUCT_BRIEF.txt",
        "OPERATIONS_BRIEF.txt",
        "docs/WORKLOG.md",
        "docs/UNIVERSAL_MASTER_PROMPT.txt",
        "docs/screenshots/fictional-course.png",
        ".github/ISSUE_TEMPLATE/bug_report.yml",
        ".github/ISSUE_TEMPLATE/question.yaml",
        ".github/PULL_REQUEST_TEMPLATE.md",
        ".github/PULL_REQUEST_TEMPLATE/feature.md",
    ] {
        assert_eq!(
            classify_change_paths(&[path]).profile,
            ScopeProfile::Docs,
            "{path}"
        );
    }
}

#[test]
fn ordinary_frontend_and_static_changes_use_standard_acceptance() {
    for path in [
        "frontend/app/pages/dashboard.vue",
        "frontend/app/pages/help.vue",
        "frontend/app/components/ui/Button.vue",
        "frontend/app/components/operations/ScheduleTable.ts",
        "frontend/app/assets/main.css",
        "frontend/public/brand/logo.svg",
        "frontend/public/brand/heading.woff2",
        "frontend/public/icons/app.png",
        "public/brand/logo.svg",
        "public/brand/heading.woff2",
        "public/icons/app.png",
    ] {
        assert_eq!(
            classify_change_paths(&["docs/WORKLOG.md", path]).profile,
            ScopeProfile::Standard,
            "{path}"
        );
    }
}

#[test]
fn backend_private_access_shared_state_tooling_and_unknown_paths_require_full() {
    for path in [
        "supabase/migrations/20261116120000_change.sql",
        "supabase/templates/invite.html",
        "backend/src/bin/luminovia-worker.rs",
        "deploy/hostinger/supabase/images.lock.json",
        ".github/workflows/ci.yml",
        ".github/rulesets/checks.json",
        "scripts/ci-pr-check.mjs",
        "scripts/testing/database.mjs",
        "tests/e2e/jobs.spec.ts",
        "backend/data/course-building-blocks.json",
        "data/course-building-blocks.json",
        "design-qa.md",
        "frontend/app/lib/portal-auth.ts",
        "frontend/app/lib/queries.ts",
        "frontend/app/composables/useSession.ts",
        "frontend/app/middleware/auth.global.ts",
        "frontend/app/plugins/portal.client.ts",
        "frontend/app/router.options.ts",
        "frontend/app/app.vue",
        "frontend/nuxt.config.ts",
        "frontend/scripts/conformance.ts",
        "frontend/e2e/jobs.spec.ts",
        "frontend/e2e-academy/academy.spec.ts",
        "frontend/e2e-live/roles.spec.ts",
        "frontend/tests/unit.test.ts",
        "frontend/package.json",
        "frontend/package-lock.json",
        "frontend/app/pages/example/query-keys.ts",
        "frontend/app/components/identity.ts",
        "frontend/app/new-directory/unreviewed.ts",
        "package.json",
        "package-lock.json",
        ".node-version",
        "vite.config.ts",
        "tsconfig.json",
        "index.html",
        "AGENTS.md",
        ".github/copilot-instructions.md",
        "public/service-worker.js",
        "public/manifest.webmanifest",
        "docs/execute.mjs",
        "new-directory/unreviewed.ts",
        "src/new-directory/unreviewed.ts",
    ] {
        assert_eq!(
            classify_change_paths(&["README.md", path]).profile,
            ScopeProfile::Full,
            "{path}"
        );
    }
}

#[test]
fn empty_invalid_and_ambiguous_paths_fail_closed() {
    assert_eq!(classify_change_paths(&[]).profile, ScopeProfile::Full);
    for path in [
        "",
        "/docs/README.md",
        "docs/../package.json",
        "docs/./README.md",
        "docs//README.md",
        "docs\\README.md",
        "docs/newline\nprofile=docs.md",
        "docs/nul\0name.md",
    ] {
        assert_eq!(
            classify_change_paths(&[path]).profile,
            ScopeProfile::Full,
            "{path:?}"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn ready_ui_and_docs_prs_require_full_acceptance() {
    for path in ["frontend/app/pages/courses.vue", "README.md"] {
        let mut fixture = MergeGitFixture::new();
        fixture.diff = format!("{path}\0");
        let payload = draft_payload(false, "synchronize").to_string();
        let decision =
            detect_change_scope_with(&draft_inputs(), |_| Ok(payload.clone()), &fixture).await;
        assert_eq!(decision.profile, ScopeProfile::Full);
        assert!(fixture.calls.borrow().is_empty());
    }
}

#[tokio::test(flavor = "current_thread")]
async fn bound_draft_ui_and_docs_events_preserve_whitelist_optimizations() {
    for action in ["opened", "reopened", "synchronize"] {
        for (path, profile) in [
            ("frontend/app/pages/courses.vue", ScopeProfile::Standard),
            ("README.md", ScopeProfile::Docs),
        ] {
            let mut payload = draft_payload(true, action);
            payload["pull_request"]["head"]["repo"] =
                json!({ "full_name": "fictional-contributor/portal-fork" });
            let mut fixture = MergeGitFixture::new();
            fixture.diff = format!("{path}\0");
            let expected_event = abs_event_path();
            let reads = RefCell::new(Vec::new());
            let decision = detect_change_scope_with(
                &draft_inputs(),
                |p| {
                    reads.borrow_mut().push(p.to_owned());
                    assert_eq!(p, expected_event);
                    Ok(payload.to_string())
                },
                &fixture,
            )
            .await;
            assert_eq!(decision.profile, profile);
            assert_eq!(reads.borrow().as_slice(), &[expected_event]);
            assert_eq!(fixture.calls.borrow().len(), 3);
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn ready_for_review_and_invalid_draft_states_remain_full() {
    let payload = draft_payload(true, "ready_for_review").to_string();
    let decision = detect_change_scope_with(
        &draft_inputs(),
        |_| Ok(payload.clone()),
        &PanicGit("ready_for_review cannot inspect paths"),
    )
    .await;
    assert_eq!(decision.profile, ScopeProfile::Full);

    for bad_draft in [
        Value::Null,
        json!(false),
        json!(0),
        json!(1),
        json!("true"),
        json!("false"),
        json!({}),
        json!([]),
    ] {
        let mut payload = draft_payload(true, "synchronize");
        payload["pull_request"]["draft"] = bad_draft;
        let encoded = payload.to_string();
        let decision = detect_change_scope_with(
            &draft_inputs(),
            |_| Ok(encoded.clone()),
            &PanicGit("unverified draft state cannot inspect paths"),
        )
        .await;
        assert_eq!(decision.profile, ScopeProfile::Full);
    }
}

#[tokio::test(flavor = "current_thread")]
async fn wrong_repositories_identities_actions_and_merge_parents_fail_full() {
    type EventMutator = Box<dyn Fn(&mut Value)>;
    let mutations: Vec<EventMutator> = vec![
        Box::new(|e| {
            e.as_object_mut().unwrap().remove("repository");
        }),
        Box::new(|e| e["repository"]["full_name"] = json!("foreign/repository")),
        Box::new(|e| e["pull_request"]["base"]["repo"]["full_name"] = json!("foreign/repository")),
        Box::new(|e| e["pull_request"]["base"]["ref"] = json!("other-branch")),
        Box::new(|e| e["number"] = json!(0)),
        Box::new(|e| e["number"] = json!("34")),
        Box::new(|e| e["number"] = json!(9_007_199_254_740_992u64)),
        Box::new(|e| e["pull_request"]["number"] = json!(35)),
        Box::new(|e| e["pull_request"]["state"] = json!("closed")),
        Box::new(|e| e["action"] = json!("unknown")),
        Box::new(|e| {
            e.as_object_mut().unwrap().remove("action");
        }),
        Box::new(|e| {
            e.as_object_mut().unwrap().remove("pull_request");
        }),
        Box::new(|e| e["pull_request"]["base"]["sha"] = json!(contrib_sha())),
        Box::new(|e| e["pull_request"]["head"]["sha"] = json!(base_sha())),
        Box::new(|e| e["pull_request"]["base"]["sha"] = json!("invalid")),
        Box::new(|e| e["pull_request"]["head"]["sha"] = Value::Null),
    ];

    for mutate in mutations {
        let mut payload = draft_payload(true, "synchronize");
        mutate(&mut payload);
        let encoded = payload.to_string();
        let fixture = MergeGitFixture::new();
        let decision =
            detect_change_scope_with(&draft_inputs(), |_| Ok(encoded.clone()), &fixture).await;
        assert_eq!(decision.profile, ScopeProfile::Full);
        assert!(
            !fixture
                .calls
                .borrow()
                .iter()
                .any(|args| args.first().map(String::as_str) == Some("diff"))
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn invalid_runner_inputs_and_malformed_events_fail_full_without_leaking() {
    let base_inputs = draft_inputs();
    let payload_str = draft_payload(true, "synchronize").to_string();
    let bad_inputs = vec![
        ScopeInputs {
            expected_repository: Some("foreign/repository".to_owned()),
            ..base_inputs.clone()
        },
        ScopeInputs {
            expected_repository: Some(String::new()),
            ..base_inputs.clone()
        },
        ScopeInputs {
            expected_ref: Some("refs/pull/35/merge".to_owned()),
            ..base_inputs.clone()
        },
        ScopeInputs {
            expected_ref: Some("refs/pull/034/merge".to_owned()),
            ..base_inputs.clone()
        },
        ScopeInputs {
            expected_ref: Some("refs/pull/0/merge".to_owned()),
            ..base_inputs.clone()
        },
        ScopeInputs {
            expected_ref: Some("refs/pull/34/head".to_owned()),
            ..base_inputs.clone()
        },
        ScopeInputs {
            expected_ref: Some("refs/heads/main".to_owned()),
            ..base_inputs.clone()
        },
        ScopeInputs {
            expected_ref: Some("refs/pull/99999999999999999999/merge".to_owned()),
            ..base_inputs.clone()
        },
        ScopeInputs {
            expected_ref: Some(String::new()),
            ..base_inputs.clone()
        },
        ScopeInputs {
            event_path: Some(String::new()),
            ..base_inputs.clone()
        },
        ScopeInputs {
            event_path: None,
            ..base_inputs.clone()
        },
        ScopeInputs {
            event_path: Some("relative/event.json".to_owned()),
            ..base_inputs.clone()
        },
    ];
    for inputs in bad_inputs {
        let decision = detect_change_scope_with(
            &inputs,
            |_| Ok(payload_str.clone()),
            &PanicGit("invalid event data cannot inspect paths"),
        )
        .await;
        assert_eq!(decision.profile, ScopeProfile::Full);
    }

    let unreadable = detect_change_scope_with(
        &base_inputs,
        |_| Err(CiError::Io("FICTIONAL_UNREADABLE_EVENT".to_owned())),
        &PanicGit("invalid event data cannot inspect paths"),
    )
    .await;
    assert_eq!(unreadable.profile, ScopeProfile::Full);
    assert!(
        !unreadable
            .reasons
            .iter()
            .any(|r| r.contains("FICTIONAL_") || r.contains("event.json"))
    );

    for bad_json in [
        "FICTIONAL_MALFORMED_EVENT",
        "null",
        "[]",
        "{}",
        "true",
        "\"fictional\"",
    ] {
        let decision = detect_change_scope_with(
            &base_inputs,
            |_| Ok(bad_json.to_owned()),
            &PanicGit("invalid event data cannot inspect paths"),
        )
        .await;
        assert_eq!(decision.profile, ScopeProfile::Full);
    }
}

#[tokio::test(flavor = "current_thread")]
async fn rename_out_of_sensitive_path_and_deletion_require_full() {
    let payload_str = draft_payload(true, "synchronize").to_string();
    for diff in [
        "frontend/app/lib/portal-auth.ts\0docs/login.md\0",
        "supabase/migrations/20261116120000_change.sql\0",
    ] {
        let mut fixture = MergeGitFixture::new();
        fixture.diff = diff.to_owned();
        let decision =
            detect_change_scope_with(&draft_inputs(), |_| Ok(payload_str.clone()), &fixture).await;
        assert_eq!(decision.profile, ScopeProfile::Full);
    }
}

#[test]
fn output_uses_fixed_profile_and_reasons_without_reflecting_filenames() {
    let result: ScopeDecision = classify_change_paths(&["docs/[unsafe](example.invalid).md"]);
    let mut writes: Vec<(PathBuf, String)> = Vec::new();
    let mut reports: Vec<String> = Vec::new();
    write_change_scope_with(
        &result,
        Some(Path::new("/fictional/output")),
        Some(Path::new("/fictional/summary")),
        |path, content| {
            writes.push((path.to_path_buf(), content.to_owned()));
            Ok(())
        },
        |text| reports.push(text.to_owned()),
    )
    .unwrap();
    assert_eq!(
        writes[0],
        (
            PathBuf::from("/fictional/output"),
            "profile=docs\n".to_owned()
        )
    );
    assert!(writes[1].1.contains("CI profile: docs"));
    assert!(!writes[1].1.contains("unsafe"));
    assert!(!writes[1].1.contains("example.invalid"));
    assert_eq!(reports[0], writes[1].1);
}
