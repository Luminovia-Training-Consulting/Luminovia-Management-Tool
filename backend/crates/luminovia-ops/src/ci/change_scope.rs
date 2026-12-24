//! Conservative draft CI routing: ready PRs and uncertain changes receive complete acceptance.
//! This chooses work to run, never authorizes a release or replaces a test gate.

use super::github::REPOSITORY;
use super::{
    CiError, MAX_SAFE_INTEGER, append_file_text, is_sha40, parse_positive_decimal,
    safe_positive_int,
};
use serde_json::Value;
use std::collections::BTreeSet;
use std::future::Future;
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;

const MAX_GIT_OUTPUT: usize = 16 * 1024 * 1024;
const GIT_TIMEOUT: Duration = Duration::from_secs(10);

const ROOT_DOCUMENTS: &[&str] = &[
    "README.md",
    "CONTRIBUTING.md",
    "SECURITY.md",
    "CHANGELOG.md",
    "ROADMAP.md",
    "PRODUCT.md",
    "FEATURES.md",
    "PRODUCT_BRIEF.txt",
    "OPERATIONS_BRIEF.txt",
    "DEVELOPMENT.md",
    "OPERATIONS.md",
    "GUIDE.md",
    "API_REFERENCE.md",
    "LICENSE",
];

const DOC_EXTENSIONS: &[&str] = &[
    "md", "txt", "rst", "pdf", "png", "jpg", "jpeg", "webp", "gif", "svg",
];
const STATIC_ASSET_EXTENSIONS: &[&str] = &[
    "css", "png", "jpg", "jpeg", "webp", "gif", "svg", "ico", "woff", "woff2", "ttf", "otf",
];
const SOURCE_EXTENSIONS: &[&str] = &[
    "css", "js", "jsx", "ts", "tsx", "mjs", "mjsx", "mts", "mtsx", "cjs", "cjsx", "cts", "ctsx",
    "vue",
];

/// Conservative CI verification profile derived from changed paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeProfile {
    Docs,
    Standard,
    Full,
}

impl ScopeProfile {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Docs => "docs",
            Self::Standard => "standard",
            Self::Full => "full",
        }
    }
}

/// Resulting CI profile and fixed human-readable reasons (never echoing PR filenames).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeDecision {
    pub profile: ScopeProfile,
    pub reasons: Vec<&'static str>,
}

fn full(reason: &'static str) -> ScopeDecision {
    ScopeDecision {
        profile: ScopeProfile::Full,
        reasons: vec![reason],
    }
}

fn push_unique(reasons: &mut Vec<&'static str>, reason: &'static str) {
    if !reasons.contains(&reason) {
        reasons.push(reason);
    }
}

fn extension_of(path: &str) -> Option<&str> {
    let file_name = path.rsplit('/').next().unwrap_or(path);
    let (_, ext) = file_name.rsplit_once('.')?;
    (!ext.is_empty()).then_some(ext)
}

fn has_extension_ci(path: &str, allowed: &[&str]) -> bool {
    extension_of(path).is_some_and(|ext| {
        allowed
            .iter()
            .any(|candidate| ext.eq_ignore_ascii_case(candidate))
    })
}

fn has_source_extension(path: &str) -> bool {
    extension_of(path).is_some_and(|ext| SOURCE_EXTENSIONS.contains(&ext))
}

fn is_valid_relative_path(path: &str) -> bool {
    if path.is_empty()
        || path.contains('\\')
        || path.starts_with('/')
        || path.bytes().any(|b| b < 32 || b == 127)
    {
        return false;
    }
    !path.split('/').any(|part| matches!(part, "" | "." | ".."))
}

fn is_sensitive_token_path(path: &str) -> bool {
    const TOKENS: &[&str] = &[
        "query-keys",
        "query_keys",
        "query-key",
        "query_key",
        "querykeys",
        "querykey",
        "identity",
        "supabase",
        "auth",
    ];
    for component in path.split('/') {
        let lower = component.to_ascii_lowercase();
        for token in TOKENS {
            if let Some(rest) = lower.strip_prefix(token)
                && (rest.is_empty() || rest.starts_with('.') || rest.starts_with('-'))
            {
                return true;
            }
        }
    }
    false
}

fn is_issue_template(path: &str) -> bool {
    let Some(rest) = path.strip_prefix(".github/ISSUE_TEMPLATE/") else {
        return false;
    };
    !rest.is_empty()
        && !rest.contains('/')
        && (rest.ends_with(".yml") || rest.ends_with(".yaml") || rest.ends_with(".md"))
}

fn is_pr_template(path: &str) -> bool {
    if path == ".github/PULL_REQUEST_TEMPLATE.md" {
        return true;
    }
    let Some(rest) = path.strip_prefix(".github/PULL_REQUEST_TEMPLATE/") else {
        return false;
    };
    !rest.is_empty() && !rest.contains('/') && rest.ends_with(".md")
}

/// Classify a list of repository-relative paths into a conservative CI profile.
/// Unknown, empty, or malformed inputs fail closed to `ScopeProfile::Full`.
pub fn classify_change_paths(paths: &[&str]) -> ScopeDecision {
    if paths.is_empty() {
        return full("No trustworthy changed paths were available.");
    }
    let mut reasons = Vec::new();
    let mut standard = false;
    for &path in paths {
        if !is_valid_relative_path(path) {
            push_unique(
                &mut reasons,
                "An invalid or ambiguous path requires complete acceptance.",
            );
            continue;
        }
        if [
            "supabase/",
            "deploy/",
            "scripts/",
            "tests/",
            "data/",
            "backend/",
            ".github/workflows/",
            ".github/rulesets/",
        ]
        .iter()
        .any(|prefix| path.starts_with(prefix))
        {
            push_unique(
                &mut reasons,
                "Backend, delivery or test infrastructure changed.",
            );
            continue;
        }
        if path.starts_with("frontend/app/lib/")
            || path.starts_with("frontend/app/composables/")
            || path.starts_with("frontend/app/middleware/")
            || path.starts_with("frontend/app/plugins/")
            || path == "frontend/app/router.options.ts"
            || path == "frontend/app/app.vue"
            || path == "frontend/nuxt.config.ts"
            || path.starts_with("frontend/scripts/")
            || path.starts_with("frontend/e2e/")
            || path.starts_with("frontend/e2e-academy/")
            || path.starts_with("frontend/e2e-live/")
            || path.starts_with("frontend/tests/")
            || path == "frontend/package.json"
            || path == "frontend/package-lock.json"
            || is_sensitive_token_path(path)
        {
            push_unique(
                &mut reasons,
                "Shared application, identity or private-resource code changed.",
            );
            continue;
        }
        if ROOT_DOCUMENTS.contains(&path)
            || (path.starts_with("docs/") && has_extension_ci(path, DOC_EXTENSIONS))
            || is_issue_template(path)
            || is_pr_template(path)
        {
            continue;
        }
        if ((path.starts_with("frontend/app/components/")
            || path.starts_with("frontend/app/pages/")
            || path.starts_with("frontend/app/assets/"))
            && has_source_extension(path))
            || ((path.starts_with("frontend/public/") || path.starts_with("public/"))
                && has_extension_ci(path, STATIC_ASSET_EXTENSIONS))
        {
            standard = true;
            continue;
        }
        push_unique(
            &mut reasons,
            "An unrecognized or configuration path requires complete acceptance.",
        );
    }
    if !reasons.is_empty() {
        return ScopeDecision {
            profile: ScopeProfile::Full,
            reasons,
        };
    }
    if standard {
        ScopeDecision {
            profile: ScopeProfile::Standard,
            reasons: vec!["Application source or static assets changed."],
        }
    } else {
        ScopeDecision {
            profile: ScopeProfile::Docs,
            reasons: vec!["Only documentation, screenshots or contribution templates changed."],
        }
    }
}

/// Runner environment inputs used to verify draft pull-request provenance.
#[derive(Clone, Debug, Default)]
pub struct ScopeInputs {
    pub event_name: Option<String>,
    pub expected_sha: Option<String>,
    pub expected_repository: Option<String>,
    pub expected_ref: Option<String>,
    pub event_path: Option<String>,
}

impl ScopeInputs {
    pub fn from_env() -> Self {
        Self {
            event_name: std::env::var("GITHUB_EVENT_NAME").ok(),
            expected_sha: std::env::var("GITHUB_SHA").ok(),
            expected_repository: std::env::var("GITHUB_REPOSITORY").ok(),
            expected_ref: std::env::var("GITHUB_REF").ok(),
            event_path: std::env::var("GITHUB_EVENT_PATH").ok(),
        }
    }
}

fn parse_pr_merge_ref(git_ref: &str) -> Option<u64> {
    let number = git_ref.strip_prefix("refs/pull/")?.strip_suffix("/merge")?;
    parse_positive_decimal(number)
}

async fn run_git(args: &[&str]) -> Result<String, CiError> {
    let fut = Command::new("git")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    let output = timeout(GIT_TIMEOUT, fut)
        .await
        .map_err(|_| CiError::Git("Git scope command timed out.".to_owned()))?
        .map_err(|e| CiError::Git(format!("Git scope command failed to launch: {e}")))?;
    if !output.status.success() || output.stdout.len() > MAX_GIT_OUTPUT {
        return Err(CiError::Git(
            "Git scope command exited unsuccessfully.".to_owned(),
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|_| CiError::Git("Git output was not valid UTF-8.".to_owned()))
}

/// Trait abstracting read-only Git scope queries for clean unit testing.
pub trait ScopeGit {
    fn run(&self, args: &[&str]) -> impl Future<Output = Result<String, CiError>>;
}

struct SystemGit;

impl ScopeGit for SystemGit {
    async fn run(&self, args: &[&str]) -> Result<String, CiError> {
        run_git(args).await
    }
}

/// Verify draft PR event provenance and inspect the two-parent merge diff against `main`.
pub async fn detect_change_scope_with<FRead, G>(
    inputs: &ScopeInputs,
    read_event: FRead,
    git: &G,
) -> ScopeDecision
where
    FRead: FnOnce(&str) -> Result<String, CiError>,
    G: ScopeGit,
{
    if inputs.event_name.as_deref() != Some("pull_request") {
        return full("Main, manual and other non-PR events require complete acceptance.");
    }
    if !inputs.expected_sha.as_deref().is_some_and(is_sha40) {
        return full("The PR event did not identify an exact checked-out revision.");
    }
    let expected_sha = inputs.expected_sha.as_deref().unwrap_or("");
    let Some(event_path) = inputs.event_path.as_deref() else {
        return full("A canonical runner event path is required for draft scope.");
    };
    if !Path::new(event_path).is_absolute() {
        return full("A canonical runner event path is required for draft scope.");
    }
    let Ok(raw_event) = read_event(event_path) else {
        return full(
            "Draft event or Git scope could not be verified; complete acceptance is required.",
        );
    };
    let Ok(event) = serde_json::from_str::<Value>(&raw_event) else {
        return full(
            "Draft event or Git scope could not be verified; complete acceptance is required.",
        );
    };
    if event.get("action").and_then(Value::as_str) == Some("ready_for_review") {
        return full("Ready-for-review events require complete acceptance.");
    }

    let pr = event.get("pull_request");
    let action_ok = event
        .get("action")
        .and_then(Value::as_str)
        .is_some_and(|a| matches!(a, "opened" | "reopened" | "synchronize"));
    let event_number = event.get("number").and_then(safe_positive_int);
    let pr_number = pr.and_then(|p| p.get("number")).and_then(safe_positive_int);
    let ref_number = inputs.expected_ref.as_deref().and_then(parse_pr_merge_ref);
    let base_sha = pr
        .and_then(|p| p.get("base"))
        .and_then(|b| b.get("sha"))
        .and_then(Value::as_str);
    let head_sha = pr
        .and_then(|p| p.get("head"))
        .and_then(|h| h.get("sha"))
        .and_then(Value::as_str);

    let metadata_ok = inputs.expected_repository.as_deref() == Some(REPOSITORY)
        && event
            .get("repository")
            .and_then(|r| r.get("full_name"))
            .and_then(Value::as_str)
            == Some(REPOSITORY)
        && action_ok
        && pr.and_then(|p| p.get("draft")).and_then(Value::as_bool) == Some(true)
        && pr.and_then(|p| p.get("state")).and_then(Value::as_str) == Some("open")
        && event_number.is_some()
        && event_number == pr_number
        && ref_number == event_number
        && event_number.is_some_and(|n| n <= MAX_SAFE_INTEGER)
        && pr
            .and_then(|p| p.get("base"))
            .and_then(|b| b.get("repo"))
            .and_then(|r| r.get("full_name"))
            .and_then(Value::as_str)
            == Some(REPOSITORY)
        && pr
            .and_then(|p| p.get("base"))
            .and_then(|b| b.get("ref"))
            .and_then(Value::as_str)
            == Some("main")
        && base_sha.is_some_and(is_sha40)
        && head_sha.is_some_and(is_sha40);

    if !metadata_ok {
        return full("Only a verified open draft PR snapshot may reduce CI work.");
    }
    let Some((base_sha, head_sha)) = base_sha.zip(head_sha) else {
        return full("Only a verified open draft PR snapshot may reduce CI work.");
    };

    let Ok(head_out) = git.run(&["rev-parse", "--verify", "HEAD"]).await else {
        return full(
            "Draft event or Git scope could not be verified; complete acceptance is required.",
        );
    };
    let head = head_out.trim();
    if head != expected_sha {
        return full("The checkout does not match the PR event revision.");
    }

    let Ok(parents_out) = git.run(&["rev-list", "--parents", "-n", "1", head]).await else {
        return full(
            "Draft event or Git scope could not be verified; complete acceptance is required.",
        );
    };
    let parents: Vec<&str> = parents_out.split_whitespace().collect();
    if parents.len() != 3 || parents[0] != head || !parents.iter().all(|v| is_sha40(v)) {
        return full("The PR checkout is not an inspectable two-parent merge.");
    }
    if parents[1] != base_sha || parents[2] != head_sha {
        return full("The draft event does not match the tested base and source.");
    }

    let Ok(changed) = git
        .run(&[
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            parents[1],
            head,
            "--",
        ])
        .await
    else {
        return full(
            "Draft event or Git scope could not be verified; complete acceptance is required.",
        );
    };
    let Some(trimmed) = changed.strip_suffix('\0') else {
        return full("Git did not return a complete nonempty changed-path list.");
    };
    let paths: Vec<&str> = trimmed.split('\0').collect();
    // Preserve deterministic de-duplication while keeping classification conservative.
    let _unique_count = paths.iter().collect::<BTreeSet<_>>().len();
    classify_change_paths(&paths)
}

/// Format fixed Actions output and step summary text without reflecting PR filenames.
pub fn write_change_scope_with<FAppend, FReport>(
    decision: &ScopeDecision,
    output_path: Option<&Path>,
    summary_path: Option<&Path>,
    mut append: FAppend,
    mut report: FReport,
) -> Result<(), CiError>
where
    FAppend: FnMut(&Path, &str) -> Result<(), CiError>,
    FReport: FnMut(&str),
{
    if let Some(output) = output_path {
        append(output, &format!("profile={}\n", decision.profile.as_str()))?;
    }
    let bullets = decision
        .reasons
        .iter()
        .map(|reason| format!("- {reason}"))
        .collect::<Vec<_>>()
        .join("\n");
    let explanation = format!("CI profile: {}\n\n{bullets}\n", decision.profile.as_str());
    if let Some(summary) = summary_path {
        append(summary, &explanation)?;
    }
    report(&explanation);
    Ok(())
}

/// CLI entrypoint for `luminovia-ci change-scope`.
pub async fn cli(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("change-scope accepts no positional arguments.");
        return ExitCode::FAILURE;
    }
    let inputs = ScopeInputs::from_env();
    let decision = detect_change_scope_with(
        &inputs,
        |path| {
            std::fs::read_to_string(path)
                .map_err(|e| CiError::Io(format!("Unable to read event file: {e}")))
        },
        &SystemGit,
    )
    .await;

    let output = std::env::var_os("GITHUB_OUTPUT")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from);
    let summary = std::env::var_os("GITHUB_STEP_SUMMARY")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from);
    if let Err(err) = write_change_scope_with(
        &decision,
        output.as_deref(),
        summary.as_deref(),
        append_file_text,
        |text| println!("{text}"),
    ) {
        eprintln!("{err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
