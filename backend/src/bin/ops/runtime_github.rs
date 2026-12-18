//! Manages an owned local GitHub preview pinned to exact main SHAs.
//!
//! Ported from `scripts/runtime-github.mjs`.

use super::local_ops::private_write;
pub use super::runtime_github_cli::run_runtime_github;
use super::runtime_github_config::github_preview_config;
use super::runtime_github_fs::{
    extract_major_version, git_environment, json_file, owned_directory, regular_file,
    resolve_migration_planner, runtime_environment,
};
use super::runtime_test_exec::run_command;
use super::runtime_test_lock::acquire_test_lock;
use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const REPOSITORY: &str =
    "https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool.git";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct PreviewOwner {
    version: u8,
    checkout: String,
    repository: String,
    project: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceRecord {
    pub sha: String,
    #[serde(rename = "configHash")]
    pub config_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TransitionRecord {
    from: Option<String>,
    to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationDelta {
    pub migrations: Vec<MigrationEntry>,
    pub review: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationEntry {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewPlan {
    pub sha: String,
    pub previous: Option<String>,
    pub project: String,
    pub migrations: Vec<String>,
    pub review: Vec<Value>,
    pub digest: String,
}

pub struct GitHubPreview {
    pub checkout: PathBuf,
    pub repository: String,
    pub base: PathBuf,
    pub source: PathBuf,
    pub project: String,
    owner: PreviewOwner,
}

impl GitHubPreview {
    pub fn new(checkout: &Path, fixture_repository: Option<&str>) -> Result<Self, String> {
        let canonical = fs::canonicalize(checkout)
            .map_err(|e| format!("failed to canonicalize {}: {e}", checkout.display()))?;
        let mut repository = REPOSITORY.to_owned();
        if let Some(fixture) = fixture_repository {
            let url = reqwest::Url::parse(fixture)
                .map_err(|_| "Only an owned local temporary Git fixture is allowed.".to_owned())?;
            if url.scheme() != "file" || url.host_str().is_some_and(|h| !h.is_empty()) {
                return Err("Only an owned local temporary Git fixture is allowed.".to_owned());
            }
            let file_path = url
                .to_file_path()
                .map_err(|_| "Only an owned local temporary Git fixture is allowed.".to_owned())?;
            let canon_fixture = fs::canonicalize(&file_path)
                .map_err(|_| "Only an owned local temporary Git fixture is allowed.".to_owned())?;
            let canon_tmp = fs::canonicalize(std::env::temp_dir())
                .map_err(|_| "Only an owned local temporary Git fixture is allowed.".to_owned())?;
            if !canon_fixture.starts_with(&canon_tmp) {
                return Err("Only an owned local temporary Git fixture is allowed.".to_owned());
            }
            repository = fixture.to_owned();
        }
        let checkout_str = canonical.to_string_lossy().into_owned();
        let project = format!(
            "luminovia-portal-github-{}",
            &sha256_hex(checkout_str.as_bytes())[..12]
        );
        let base = canonical.join(".local/github-preview");
        let source = base.join("source");
        let owner = PreviewOwner {
            version: 1,
            checkout: checkout_str,
            repository: repository.clone(),
            project: project.clone(),
        };
        Ok(Self {
            checkout: canonical,
            repository,
            base,
            source,
            project,
            owner,
        })
    }

    pub fn initialise(&self) -> Result<(), String> {
        owned_directory(&self.checkout.join(".local"))?;
        owned_directory(&self.base)?;
        let file = self.base.join("owner.json");
        if file.exists() {
            let existing: PreviewOwner = json_file(&file)?;
            if existing != self.owner {
                return Err("GitHub preview belongs to another checkout or source.".to_owned());
            }
        } else {
            if self.source.exists() {
                return Err("Unregistered preview source refused.".to_owned());
            }
            let text = serde_json::to_string(&self.owner).map_err(|e| e.to_string())?;
            private_write(&file, &text)?;
        }
        Ok(())
    }

    pub fn lock(&self) -> Result<super::runtime_test_lock::TestLockGuard, String> {
        self.initialise()?;
        acquire_test_lock(&self.base.join("command-lock"), &self.checkout).map_err(|err| {
            if err.0.contains("An isolated Portal test is already running") {
                "A GitHub preview command is already running; wait for it to finish.".to_owned()
            } else {
                err.0
            }
        })
    }

    pub(super) async fn git(&self, args: &[&str], cwd: Option<&Path>) -> Result<String, String> {
        let target_dir = cwd.unwrap_or(&self.source);
        let mut full_args = vec![
            "-c".to_owned(),
            "core.hooksPath=/dev/null".to_owned(),
            "-C".to_owned(),
            target_dir.to_string_lossy().into_owned(),
        ];
        full_args.extend(args.iter().map(|&s| s.to_owned()));
        run_command(
            Path::new("git"),
            &full_args,
            &self.checkout,
            &git_environment(),
            Duration::from_secs(120),
            true,
            None,
        )
        .await
        .map_err(|_| {
            format!(
                "Git {} failed; check access/network and the managed checkout. No stale source was started.",
                args.first().copied().unwrap_or("")
            )
        })
    }

    pub fn state(&self) -> Result<Option<SourceRecord>, String> {
        let file = self.base.join("source.json");
        match fs::symlink_metadata(&file) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(format!("failed to stat {}: {err}", file.display())),
            Ok(_) => {}
        }
        let rec: SourceRecord = json_file(&file)?;
        if !is_lower_hex(&rec.sha, 40) || !is_lower_hex(&rec.config_hash, 64) {
            return Err("Invalid GitHub preview source record.".to_owned());
        }
        Ok(Some(rec))
    }

    pub async fn validate_source(&self) -> Result<(), String> {
        if !self.source.exists() {
            return Ok(());
        }
        owned_directory(&self.source)?;
        owned_directory(&self.source.join(".git"))?;
        if self
            .git(&["remote", "get-url", "origin"], None)
            .await?
            .trim()
            != self.repository
        {
            return Err("GitHub preview remote was changed; refusing its source.".to_owned());
        }
        self.recover_transition().await?;
        let Some(state) = self.state()? else {
            let head = self
                .git(&["rev-parse", "--verify", "HEAD"], None)
                .await
                .unwrap_or_default();
            if !head.trim().is_empty() {
                return Err("Unregistered GitHub preview HEAD refused.".to_owned());
            }
            return Ok(());
        };
        if self.git(&["rev-parse", "HEAD"], None).await?.trim() != state.sha {
            return Err("GitHub preview HEAD was changed manually.".to_owned());
        }
        let config = regular_file(&self.source.join("supabase/config.toml"))?;
        if sha256_hex(config.as_bytes()) != state.config_hash {
            return Err(
                "Generated preview configuration was edited; no data was touched.".to_owned(),
            );
        }
        let dirty = self
            .git(&["status", "--porcelain", "--untracked-files=all"], None)
            .await?;
        let trimmed = dirty.trim();
        if !trimmed.is_empty() && trimmed != "M supabase/config.toml" {
            return Err(
                "Preview contains edited or untracked source; preserve your changes before updating."
                    .to_owned(),
            );
        }
        Ok(())
    }

    async fn recover_transition(&self) -> Result<(), String> {
        let path = self.base.join("transition.json");
        if !path.exists() {
            return Ok(());
        }
        let transition: TransitionRecord = json_file(&path)?;
        if !is_lower_hex(&transition.to, 40)
            || transition
                .from
                .as_deref()
                .is_some_and(|s| !is_lower_hex(s, 40))
        {
            return Err("Invalid interrupted GitHub update record.".to_owned());
        }
        let head = self
            .git(&["rev-parse", "--verify", "HEAD"], None)
            .await
            .unwrap_or_default();
        let head = head.trim();
        if head.is_empty() && transition.from.is_none() {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
            return Ok(());
        }
        if head != transition.to && transition.from.as_deref() != Some(head) {
            return Err(
                "Interrupted preview update has an unexpected HEAD; source is unchanged."
                    .to_owned(),
            );
        }
        let dirty = self
            .git(&["status", "--porcelain", "--untracked-files=all"], None)
            .await?;
        let trimmed = dirty.trim();
        if !trimmed.is_empty() && trimmed != "M supabase/config.toml" {
            return Err(
                "Interrupted preview update contains user edits; refusing recovery.".to_owned(),
            );
        }
        let show_arg = format!("{head}:supabase/config.toml");
        let canonical = self.git(&["show", &show_arg], None).await?;
        let overlay =
            github_preview_config(&canonical, &self.project).map_err(|e| e.to_string())?;
        let current = regular_file(&self.source.join("supabase/config.toml"))?;
        if current != canonical && current != overlay {
            return Err(
                "Interrupted preview configuration was manually changed; refusing recovery."
                    .to_owned(),
            );
        }
        private_write(&self.source.join("supabase/config.toml"), &overlay)?;
        let record = json!({
            "sha": head,
            "configHash": sha256_hex(overlay.as_bytes()),
        });
        private_write(&self.base.join("source.json"), &(record.to_string() + "\n"))?;
        fs::remove_file(&path).map_err(|e| e.to_string())?;
        Ok(())
    }

    async fn migration_delta(
        &self,
        revision: &str,
        previous: Option<&str>,
    ) -> Result<MigrationDelta, String> {
        let planner = resolve_migration_planner(&self.checkout)?;
        let mut args = vec!["preview-delta", revision];
        if let Some(prev) = previous {
            args.push(prev);
        }
        let output = Command::new(&planner)
            .args(&args)
            .current_dir(&self.source)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .output()
            .map_err(|_| {
                "Invalid migration history in preview; preview data is unchanged.".to_owned()
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr == "historical\n" {
                return Err(
                    "Historical migration changed or disappeared; preview data is unchanged."
                        .to_owned(),
                );
            }
            if stderr == "backdated\n" {
                return Err("Backdated migration refused; preview data is unchanged.".to_owned());
            }
            return Err(
                "Invalid migration history in preview; preview data is unchanged.".to_owned(),
            );
        }
        serde_json::from_slice(&output.stdout).map_err(|_| "Missing migration receipt.".to_owned())
    }

    pub async fn fetch_latest(&self) -> Result<PreviewPlan, String> {
        self.initialise()?;
        if !self.source.exists() {
            owned_directory(&self.source)?;
            self.git(&["init", "--quiet"], None).await?;
            self.git(&["remote", "add", "origin", &self.repository], None)
                .await?;
            self.git(
                &[
                    "config",
                    "remote.origin.pushurl",
                    "disabled://preview-never-push",
                ],
                None,
            )
            .await?;
        }
        self.validate_source().await?;
        self.git(
            &[
                "fetch",
                "--no-tags",
                "origin",
                "+refs/heads/main:refs/remotes/origin/main",
            ],
            None,
        )
        .await?;
        let sha = self
            .git(&["rev-parse", "refs/remotes/origin/main"], None)
            .await?
            .trim()
            .to_owned();
        if !is_lower_hex(&sha, 40) {
            return Err("GitHub did not return an exact main commit.".to_owned());
        }
        let state = self.state()?;
        if let Some(ref st) = state
            && st.sha != sha
            && self
                .git(&["merge-base", "--is-ancestor", &st.sha, &sha], None)
                .await
                .is_err()
        {
            return Err(
                "GitHub main no longer descends from the preview; rollback/reset is refused."
                    .to_owned(),
            );
        }
        let entries_raw = self
            .git(&["ls-tree", "-r", "--name-only", &sha], None)
            .await?;
        let entries: Vec<&str> = entries_raw.trim().split('\n').collect();
        for &path in &entries {
            if path.starts_with(".local/")
                || path.starts_with("node_modules/")
                || (path.starts_with(".env") && path != ".env.example")
                || path.starts_with("supabase/.temp/")
                || path.starts_with("supabase/.branches/")
            {
                return Err(
                    "Latest source tracks private/generated state; refusing checkout.".to_owned(),
                );
            }
        }
        for req in [
            "portal",
            "package.json",
            "package-lock.json",
            "supabase/config.toml",
        ] {
            if !entries.contains(&req) {
                return Err("Latest source does not support the local Portal runtime.".to_owned());
            }
        }
        let show_cfg = format!("{sha}:supabase/config.toml");
        let config = self.git(&["show", &show_cfg], None).await?;
        github_preview_config(&config, &self.project).map_err(|e| e.to_string())?;
        let major = extract_major_version(&config);
        if let Some(ref st) = state {
            let before_arg = format!("{}:supabase/config.toml", st.sha);
            let before = self.git(&["show", &before_arg], None).await?;
            if extract_major_version(&before) != major {
                return Err(
                    "PostgreSQL major changes need an explicit migration; preview data is unchanged."
                        .to_owned(),
                );
            }
        }
        let delta = self
            .migration_delta(&sha, state.as_ref().map(|s| s.sha.as_str()))
            .await?;
        let digest_input = json!({
            "sha": sha,
            "previous": state.as_ref().map(|s| &s.sha),
            "migrations": delta.migrations.iter().map(|m| json!({"path": m.path, "sha256": m.sha256})).collect::<Vec<_>>(),
        })
        .to_string();
        let digest = sha256_hex(digest_input.as_bytes());
        let plan = PreviewPlan {
            sha,
            previous: state.map(|s| s.sha),
            project: self.project.clone(),
            migrations: delta.migrations.into_iter().map(|m| m.path).collect(),
            review: delta.review,
            digest,
        };
        let plan_text = serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?;
        private_write(&self.base.join("plan.json"), &(plan_text + "\n"))?;
        Ok(plan)
    }

    pub async fn runtime(&self, action: &str, directory: Option<&Path>) -> Result<String, String> {
        let dir = directory.unwrap_or(&self.source);
        if matches!(action, "start" | "up" | "restart")
            && std::env::var("PORTAL_RUST_STORAGE_ONLY")
                .as_deref()
                .unwrap_or("0")
                != "0"
        {
            return Err("This local Supabase launcher requires legacy mode.".to_owned());
        }
        for name in [".env.local", ".env.test.local"] {
            let p = dir.join(name);
            if p.exists() {
                let _ = regular_file(&p)?;
            }
        }
        fn inspect_tree(path: &Path) -> Result<(), String> {
            let meta = fs::symlink_metadata(path)
                .map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
            if meta.file_type().is_symlink() {
                return Err("Foreign or symlinked private preview state refused.".to_owned());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.uid() != rustix::process::getuid().as_raw() {
                    return Err("Foreign or symlinked private preview state refused.".to_owned());
                }
            }
            if meta.is_dir() {
                for entry in fs::read_dir(path)
                    .map_err(|e| format!("failed to read {}: {e}", path.display()))?
                {
                    let entry = entry.map_err(|e| e.to_string())?;
                    inspect_tree(&entry.path())?;
                }
            }
            Ok(())
        }
        let local_dir = dir.join(".local");
        if fs::symlink_metadata(&local_dir).is_ok() {
            inspect_tree(&local_dir)?;
        }
        let timeout = if action == "test" {
            Duration::from_secs(7200)
        } else {
            Duration::from_secs(720)
        };
        let cli_mjs = dir.join("scripts/runtime-cli.mjs");
        if cli_mjs.exists() {
            run_command(
                Path::new("node"),
                &[cli_mjs.to_string_lossy().into_owned(), action.to_owned()],
                dir,
                &runtime_environment(),
                timeout,
                false,
                None,
            )
            .await
        } else {
            run_command(
                &dir.join("portal"),
                &[action.to_owned()],
                dir,
                &runtime_environment(),
                timeout,
                false,
                None,
            )
            .await
        }
    }
}
