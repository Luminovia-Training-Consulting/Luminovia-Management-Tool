//! Isolated local PR preview launcher for downloaded CI preview packages.
//!
//! Ported from `scripts/runtime-pr-preview.mjs`.

use super::runtime_github_config::pr_preview_config;
use super::runtime_test_exec::{copy_dir_filtered, run_command};
use super::runtime_test_snapshot::runtime_snapshot_source;
use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

const MAX_SAFE_INT: u64 = 9_007_199_254_740_991;

#[derive(Debug, Deserialize)]
struct PrPreviewManifest {
    version: u8,
    kind: String,
    hosted: bool,
    pull_request: u64,
    run_id: u64,
    run_attempt: u64,
    source_head: String,
    tested_revision: String,
    archive_sha256: String,
    source_config_sha256: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct PrPreviewOwner {
    version: u8,
    directory: String,
    archive: String,
    tested_revision: String,
    source_head: String,
    project: String,
    config: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedPrPreview {
    pub directory: PathBuf,
    pub source: PathBuf,
    pub project: String,
    pub site: &'static str,
    pub api: u16,
    pub mail: u16,
}

fn owned(path: &Path, is_dir: bool) -> Result<(), String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "Unowned or symlinked PR preview material refused.".to_owned())?;
    if meta.file_type().is_symlink() || (is_dir && !meta.is_dir()) || (!is_dir && !meta.is_file()) {
        return Err("Unowned or symlinked PR preview material refused.".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != rustix::process::getuid().as_raw() {
            return Err("Unowned or symlinked PR preview material refused.".to_owned());
        }
    }
    Ok(())
}

fn inspect_private(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "Unowned or symlinked PR runtime state refused.".to_owned())?;
    if meta.file_type().is_symlink() {
        return Err("Unowned or symlinked PR runtime state refused.".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != rustix::process::getuid().as_raw() {
            return Err("Unowned or symlinked PR runtime state refused.".to_owned());
        }
    }
    if meta.is_dir() {
        for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            inspect_private(&entry.path())?;
        }
    }
    Ok(())
}

fn is_positive_safe(v: u64) -> bool {
    (1..=MAX_SAFE_INT).contains(&v)
}

pub fn prepare_packaged_preview(package_directory: &Path) -> Result<PreparedPrPreview, String> {
    let directory = fs::canonicalize(package_directory)
        .map_err(|_| "Unowned or symlinked PR preview material refused.".to_owned())?;
    owned(&directory, true)?;
    let manifest_path = directory.join("manifest.json");
    owned(&manifest_path, false)?;
    let manifest_raw = fs::read_to_string(&manifest_path)
        .map_err(|_| "Invalid exact-source local preview manifest.".to_owned())?;
    let manifest: PrPreviewManifest = serde_json::from_str(&manifest_raw)
        .map_err(|_| "Invalid exact-source local preview manifest.".to_owned())?;

    if manifest.version != 1
        || manifest.kind != "local-pr-preview"
        || manifest.hosted
        || !is_positive_safe(manifest.pull_request)
        || !is_positive_safe(manifest.run_id)
        || !is_positive_safe(manifest.run_attempt)
        || !is_lower_hex(&manifest.source_head, 40)
        || !is_lower_hex(&manifest.tested_revision, 40)
        || !is_lower_hex(&manifest.archive_sha256, 64)
        || !is_lower_hex(&manifest.source_config_sha256, 64)
    {
        return Err("Invalid exact-source local preview manifest.".to_owned());
    }

    let archive = directory.join("portal-source.tar.gz");
    owned(&archive, false)?;
    let archive_bytes = fs::read(&archive).map_err(|e| e.to_string())?;
    if sha256_hex(&archive_bytes) != manifest.archive_sha256 {
        return Err("The local preview archive checksum changed.".to_owned());
    }

    let canonical = directory.join("portal");
    owned(&canonical, true)?;
    owned(&canonical.join("supabase"), true)?;
    let canonical_config = canonical.join("supabase/config.toml");
    owned(&canonical_config, false)?;
    let original = fs::read_to_string(&canonical_config).map_err(|e| e.to_string())?;
    if sha256_hex(original.as_bytes()) != manifest.source_config_sha256
        || canonical.join(".local").exists()
        || canonical.join(".env.test.local").exists()
    {
        return Err(
            "The extracted source must remain pristine; use the packaged preview launcher."
                .to_owned(),
        );
    }

    let dir_str = directory.to_string_lossy().into_owned();
    let project = format!(
        "luminovia-portal-pr-{}-{}",
        manifest.pull_request,
        &sha256_hex(format!("{dir_str}:{}", manifest.tested_revision).as_bytes())[..12]
    );
    let config = pr_preview_config(&original, &project).map_err(|e| e.to_string())?;
    let base = directory.join(".preview");
    let source = base.join("source");
    let owner = PrPreviewOwner {
        version: 1,
        directory: dir_str,
        archive: manifest.archive_sha256,
        tested_revision: manifest.tested_revision,
        source_head: manifest.source_head,
        project: project.clone(),
        config: sha256_hex(config.as_bytes()),
    };

    if !base.exists() {
        fs::create_dir(&base).map_err(|e| format!("failed to create .preview: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&base, fs::Permissions::from_mode(0o700));
        }
        let setup_res: Result<(), String> = (|| {
            copy_dir_filtered(&canonical, &source, &|p| {
                runtime_snapshot_source(p, &canonical)
            })?;
            owned(&source.join("portal"), false)?;
            let cfg_path = source.join("supabase/config.toml");
            fs::write(&cfg_path, &config).map_err(|e| e.to_string())?;
            let owner_path = base.join("owner.json");
            let mut file = {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .mode(0o600)
                        .open(&owner_path)
                }
                #[cfg(not(unix))]
                {
                    OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&owner_path)
                }
            }
            .map_err(|e| format!("failed to write owner.json: {e}"))?;
            let owner_str = serde_json::to_string(&owner).map_err(|e| e.to_string())?;
            writeln!(file, "{owner_str}").map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&cfg_path, fs::Permissions::from_mode(0o600));
            }
            Ok(())
        })();
        if let Err(err) = setup_res {
            let _ = fs::remove_dir_all(&base);
            return Err(err);
        }
    } else {
        owned(&base, true)?;
        owned(&base.join("owner.json"), false)?;
        let existing_raw =
            fs::read_to_string(base.join("owner.json")).map_err(|e| e.to_string())?;
        let existing: PrPreviewOwner = serde_json::from_str(&existing_raw).map_err(|_| {
            "PR preview directory belongs to another source or location.".to_owned()
        })?;
        if existing != owner {
            return Err("PR preview directory belongs to another source or location.".to_owned());
        }
    }

    owned(&source, true)?;
    owned(&source.join("portal"), false)?;
    owned(&source.join("supabase"), true)?;
    owned(&source.join("supabase/config.toml"), false)?;
    let active_cfg = fs::read(source.join("supabase/config.toml")).map_err(|e| e.to_string())?;
    if sha256_hex(&active_cfg) != owner.config {
        return Err(
            "PR runtime identity or ports changed; refusing the preview command.".to_owned(),
        );
    }
    for name in [".local", ".env.local", ".env.test.local"] {
        let p = source.join(name);
        if p.exists() {
            inspect_private(&p)?;
        }
    }

    Ok(PreparedPrPreview {
        directory,
        source,
        project,
        site: "http://127.0.0.1:5473",
        api: 57321,
        mail: 57324,
    })
}

fn pr_preview_env() -> BTreeMap<String, String> {
    const PREFIXES: &[&str] = &[
        "SUPABASE_",
        "VITE_",
        "E2E_",
        "PORTAL_",
        "S3_",
        "AWS_",
        "SMTP_",
        "OPENAI_",
        "RESEND_",
        "GH_",
        "GITHUB_",
        "GIT_",
    ];
    std::env::vars()
        .filter(|(k, _)| {
            !PREFIXES.iter().any(|p| k.starts_with(p))
                && !matches!(
                    k.as_str(),
                    "DATABASE_URL" | "PGPASSWORD" | "NPM_TOKEN" | "NODE_AUTH_TOKEN"
                )
        })
        .collect()
}

/// CLI entrypoint for `--runtime-pr-preview <package-dir> [action]`.
pub async fn run_runtime_pr_preview(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --runtime-pr-preview <package-dir> [start|restart|stop|status|credentials|prepare]"
        );
        return ExitCode::SUCCESS;
    }
    let (pkg_dir, action) = match args {
        [dir] => (Path::new(dir.as_str()), "start"),
        [dir, act] => (Path::new(dir.as_str()), act.as_str()),
        _ => {
            eprintln!("Use ./preview start|restart|stop|status|credentials|prepare.");
            return ExitCode::FAILURE;
        }
    };
    if !matches!(
        action,
        "start" | "restart" | "stop" | "status" | "credentials" | "prepare"
    ) {
        eprintln!("Use ./preview start|restart|stop|status|credentials|prepare.");
        return ExitCode::FAILURE;
    }
    if matches!(action, "start" | "restart")
        && std::env::var("PORTAL_RUST_STORAGE_ONLY")
            .as_deref()
            .unwrap_or("0")
            != "0"
    {
        eprintln!("The packaged Supabase preview requires legacy mode.");
        return ExitCode::FAILURE;
    }

    let preview = match prepare_packaged_preview(pkg_dir) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    if action == "prepare" {
        println!(
            "PR preview prepared: {}; private project {}. No service was started.",
            preview.site, preview.project
        );
        return ExitCode::SUCCESS;
    }

    let cli_mjs = preview.source.join("scripts/runtime-cli.mjs");
    let res = if cli_mjs.exists() {
        run_command(
            Path::new("node"),
            &[cli_mjs.to_string_lossy().into_owned(), action.to_owned()],
            &preview.source,
            &pr_preview_env(),
            Duration::from_secs(720),
            false,
            None,
        )
        .await
    } else {
        run_command(
            &preview.source.join("portal"),
            &[action.to_owned()],
            &preview.source,
            &pr_preview_env(),
            Duration::from_secs(720),
            false,
            None,
        )
        .await
    };

    match res {
        Ok(_) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANONICAL_CFG: &str = r#"project_id = "luminovia-portal"
[api]
port = 54321
[db]
port = 54322
shadow_port = 54320
[local_smtp]
port = 54324
[edge_runtime]
inspector_port = 8083
[auth]
site_url = "http://127.0.0.1:5173"
additional_redirect_urls = ["http://127.0.0.1:5173/auth/callback"]
"#;

    #[test]
    fn prepares_pr_preview_and_refuses_tampering() {
        let dir = tempfile::tempdir().unwrap();
        let pkg = dir.path();
        let archive_bytes = b"fictional-archive-tar-gz";
        fs::write(pkg.join("portal-source.tar.gz"), archive_bytes).unwrap();
        fs::create_dir_all(pkg.join("portal/supabase")).unwrap();
        fs::write(pkg.join("portal/portal"), "#!/bin/sh\n").unwrap();
        fs::write(pkg.join("portal/supabase/config.toml"), CANONICAL_CFG).unwrap();
        let manifest = serde_json::json!({
            "version": 1,
            "kind": "local-pr-preview",
            "hosted": false,
            "pull_request": 5,
            "run_id": 41,
            "run_attempt": 1,
            "source_head": "a".repeat(40),
            "tested_revision": "b".repeat(40),
            "archive_sha256": sha256_hex(archive_bytes),
            "source_config_sha256": sha256_hex(CANONICAL_CFG.as_bytes()),
        });
        fs::write(pkg.join("manifest.json"), manifest.to_string()).unwrap();

        let prepared = prepare_packaged_preview(pkg).unwrap();
        assert!(prepared.project.starts_with("luminovia-portal-pr-5-"));
        let active_cfg = fs::read_to_string(prepared.source.join("supabase/config.toml")).unwrap();
        assert!(active_cfg.contains("port = 57321"));
        assert!(active_cfg.contains("http://127.0.0.1:5473"));

        // Tampering with generated config fails closed.
        fs::write(
            prepared.source.join("supabase/config.toml"),
            r#"project_id="luminovia-portal""#,
        )
        .unwrap();
        assert!(
            prepare_packaged_preview(pkg)
                .unwrap_err()
                .contains("identity or ports")
        );
    }

    #[test]
    fn preview_workflows_keep_trusted_checkout_and_readonly_producer() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let writer =
            fs::read_to_string(repo_root.join(".github/workflows/pr-previews.yml")).unwrap();
        assert!(writer.contains("ref: ${{ github.event.repository.default_branch }}"));
        assert!(writer.contains("deployments: write"));
        assert!(writer.contains("workflow_dispatch:"));
        for forbidden in [
            "workflow_run:",
            "pull_request_target:",
            "schedule:",
            "secrets.",
            "download-artifact@",
            "contents: write",
            "pull-requests: write",
        ] {
            assert!(
                !writer.contains(forbidden),
                "unexpected {forbidden} in pr-previews.yml"
            );
        }
        let ci = fs::read_to_string(repo_root.join(".github/workflows/ci.yml")).unwrap();
        assert!(ci.contains(
            "needs: [quality, coverage, verify, verify-selfhost, verify-browser, scope]"
        ));
        assert!(ci.contains("retention-days: 7"));
        let start = ci.find("  preview-package:").unwrap();
        let end = ci.find("  release-cms:").unwrap();
        let producer = &ci[start..end];
        for forbidden in ["secrets.", "deployments: write", "GH_TOKEN"] {
            assert!(
                !producer.contains(forbidden),
                "unexpected {forbidden} in preview-package"
            );
        }
    }
}
