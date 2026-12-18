//! Preview apply, worktree test, status, CLI entrypoint, and unit tests for `--runtime-github`.
//!
//! Ported from `scripts/runtime-github.mjs`.

use super::local_ops::private_write;
use super::runtime_github::{GitHubPreview, PreviewPlan};
use super::runtime_github_config::github_preview_config;
use super::runtime_github_fs::{json_file, owned_directory, regular_file};
use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use serde_json::{Value, json};
use std::fs;
use std::process::ExitCode;

impl GitHubPreview {
    pub async fn apply(&self, plan: &PreviewPlan, accepted: Option<&str>) -> Result<(), String> {
        if !plan.review.is_empty() && accepted != Some(plan.digest.as_str()) {
            return Err(format!(
                "New migrations require review. Run ./portal github plan, inspect its files, then explicitly use ./portal github update --accept-migration-plan {}",
                plan.digest
            ));
        }
        let before = self.state()?;
        if before.as_ref().map(|s| s.sha.as_str()) != Some(plan.sha.as_str()) {
            let transition = json!({
                "from": before.as_ref().map(|s| &s.sha),
                "to": plan.sha,
            })
            .to_string();
            private_write(&self.base.join("transition.json"), &(transition + "\n"))?;
            if before.is_some() {
                self.runtime("stop", None).await?;
                self.git(&["checkout", "HEAD", "--", "supabase/config.toml"], None)
                    .await?;
            }
            self.git(
                &["checkout", "--detach", "--no-overwrite-ignore", &plan.sha],
                None,
            )
            .await?;
            let cfg_path = self.source.join("supabase/config.toml");
            let config = github_preview_config(&regular_file(&cfg_path)?, &self.project)
                .map_err(|e| e.to_string())?;
            private_write(&cfg_path, &config)?;
            let source_rec = json!({
                "sha": plan.sha,
                "configHash": sha256_hex(config.as_bytes()),
            })
            .to_string();
            private_write(&self.base.join("source.json"), &(source_rec + "\n"))?;
            fs::remove_file(self.base.join("transition.json")).map_err(|e| e.to_string())?;
        }
        println!(
            "GitHub main: {}\nPreview: http://127.0.0.1:5373\nOwned project: {}",
            plan.sha, self.project
        );
        self.runtime("start", None).await?;
        Ok(())
    }

    pub async fn test_latest(&self, plan: &PreviewPlan) -> Result<(), String> {
        let directory = self.base.join(format!("test-{}", plan.sha));
        owned_directory(&directory)?;
        let empty = fs::read_dir(&directory)
            .map_err(|e| e.to_string())?
            .next()
            .is_none();
        if !directory.join(".git").exists() && empty {
            let dir_str = directory.to_string_lossy().into_owned();
            self.git(&["worktree", "add", "--detach", &dir_str, &plan.sha], None)
                .await?;
        }
        let pointer = regular_file(&directory.join(".git"))?;
        let linked = pointer
            .trim_end_matches('\n')
            .strip_prefix("gitdir: ")
            .ok_or_else(|| {
                "Managed test metadata points outside its owning Git clone.".to_owned()
            })?;
        let canon_linked = fs::canonicalize(linked)
            .map_err(|_| "Managed test metadata points outside its owning Git clone.".to_owned())?;
        let canon_worktrees = fs::canonicalize(self.source.join(".git"))
            .map_err(|_| "Managed test metadata points outside its owning Git clone.".to_owned())?
            .join("worktrees");
        if !canon_linked.starts_with(&canon_worktrees) {
            return Err("Managed test metadata points outside its owning Git clone.".to_owned());
        }
        if self
            .git(&["rev-parse", "HEAD"], Some(&directory))
            .await?
            .trim()
            != plan.sha
            || !self
                .git(
                    &["status", "--porcelain", "--untracked-files=all"],
                    Some(&directory),
                )
                .await?
                .trim()
                .is_empty()
        {
            return Err("Managed test checkout was changed; refusing to overwrite it.".to_owned());
        }
        println!(
            "Testing exact GitHub revision {}; preview and development data are preserved.",
            plan.sha
        );
        self.runtime("test", Some(&directory)).await?;
        println!("Test logs: {}/.local/tests/", directory.display());
        Ok(())
    }

    pub fn status(&self) -> Result<(), String> {
        self.initialise()?;
        let source = self.state()?;
        let mut phase = "not started".to_owned();
        if source.is_some() {
            let rt_path = self.source.join(".local/runtime.json");
            if rt_path.exists() {
                let state: Value = json_file(&rt_path)?;
                let pid = state["pid"].as_i64().unwrap_or(0);
                let session = state["session"].as_str().unwrap_or("");
                let state_phase = state["phase"].as_str().unwrap_or("stopped");
                #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
                let mut alive = false;
                #[cfg(target_os = "linux")]
                if pid > 1
                    && session.len() == 36
                    && let Ok(cmd_bytes) = fs::read(format!("/proc/{pid}/cmdline"))
                {
                    let cmd = String::from_utf8_lossy(&cmd_bytes);
                    let sup = self.source.join("scripts/runtime-supervisor.mjs");
                    if (cmd.contains(sup.to_string_lossy().as_ref())
                        || cmd.contains("luminovia-ops"))
                        && cmd.contains(session)
                    {
                        alive = true;
                    }
                }
                #[cfg(not(target_os = "linux"))]
                let _ = (pid, session, state_phase);
                phase = if alive {
                    state_phase.to_owned()
                } else {
                    "stopped".to_owned()
                };
            }
        }
        println!(
            "GitHub preview: {phase}\nCommit: {}\nPortal: http://127.0.0.1:5373\nSupabase: http://127.0.0.1:64321\nMailpit: http://127.0.0.1:64324\nSource/logs: {}",
            source
                .as_ref()
                .map(|s| s.sha.as_str())
                .unwrap_or("none yet"),
            self.source.display()
        );
        Ok(())
    }
}

/// CLI entrypoint for `--runtime-github`.
pub async fn run_runtime_github(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --runtime-github [start|update|test|plan|status|stop|credentials] [--accept-migration-plan <SHA256>]"
        );
        return ExitCode::SUCCESS;
    }
    match run_runtime_github_impl(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn run_runtime_github_impl(args: &[String]) -> Result<(), String> {
    let action = args.first().map(String::as_str).unwrap_or("start");
    let accepted =
        if args.len() == 3 && args[1] == "--accept-migration-plan" && is_lower_hex(&args[2], 64) {
            Some(args[2].as_str())
        } else {
            None
        };
    if !matches!(
        action,
        "start" | "update" | "test" | "plan" | "status" | "stop" | "credentials"
    ) || (args.len() > 1 && !(action == "update" && accepted.is_some()))
    {
        return Err(
            "Usage: ./portal github [start|update|test|plan|status|stop|credentials]; only update accepts --accept-migration-plan SHA256."
                .to_owned(),
        );
    }
    let cwd = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let preview = GitHubPreview::new(&cwd, None)?;
    if action == "status" {
        return preview.status();
    }
    let _guard = preview.lock()?;
    if matches!(action, "stop" | "credentials") {
        preview.validate_source().await?;
        if preview.state()?.is_none() {
            if action == "stop" {
                println!("GitHub preview is already stopped; no services were changed.");
                return Ok(());
            }
            return Err("No GitHub preview has been created yet.".to_owned());
        }
        preview.runtime(action, None).await?;
        return Ok(());
    }
    let plan = preview.fetch_latest().await?;
    if action == "plan" {
        println!(
            "{}",
            serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    if action == "test" {
        return preview.test_latest(&plan).await;
    }
    preview.apply(&plan, accepted).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_foreign_fixture_urls_and_reads_regular_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(GitHubPreview::new(dir.path(), Some("https://evil.example/repo.git")).is_err());
        let preview = GitHubPreview::new(dir.path(), None).unwrap();
        preview.initialise().unwrap();
        assert_eq!(preview.state().unwrap(), None);

        let state_path = preview.base.join("source.json");
        fs::write(
            &state_path,
            format!(
                r#"{{"sha":"{}","configHash":"{}"}}"#,
                "a".repeat(40),
                "b".repeat(64)
            ),
        )
        .unwrap();
        let loaded = preview.state().unwrap().unwrap();
        assert_eq!(loaded.sha, "a".repeat(40));

        fs::write(&state_path, r#"{"sha":"bad","configHash":"bad"}"#).unwrap();
        assert!(
            preview
                .state()
                .unwrap_err()
                .contains("Invalid GitHub preview source record")
        );
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_in_state_and_worktree() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let preview = GitHubPreview::new(dir.path(), None).unwrap();
        preview.initialise().unwrap();
        let outside = dir.path().join("outside.json");
        fs::write(&outside, "{}").unwrap();
        symlink(&outside, preview.base.join("source.json")).unwrap();
        assert!(
            preview
                .state()
                .unwrap_err()
                .contains("Unowned or symlinked")
        );
    }
}
