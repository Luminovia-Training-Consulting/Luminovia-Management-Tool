//! Unified operational subcommand dispatcher for `luminovia-ops`.

pub mod academy_a;
pub mod academy_cli_b;
pub mod admin_reset;
pub mod api_catalogue;
pub mod api_reference;
pub mod caddy_check;
pub mod course_catalogue;
pub mod examples_cli;
pub mod local_gateway;
pub mod local_ops;
mod local_ops_dao;
pub mod local_runtime;
pub mod lti_browser_check;
pub mod ops_db;
pub mod pdf_import;
pub mod runtime_github;
pub mod runtime_github_cli;
pub mod runtime_github_config;
pub mod runtime_github_fs {
    //! Filesystem ownership, environment sanitization, and planner resolution for GitHub preview.
    //!
    //! Ported from `scripts/runtime-github.mjs`.

    use serde::Deserialize;
    use std::collections::BTreeMap;
    use std::fs::{self, OpenOptions};
    use std::io::Read;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    pub(super) fn owned_directory(path: &Path) -> Result<(), String> {
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                if !meta.is_dir() || meta.file_type().is_symlink() {
                    return Err("Unowned or symlinked GitHub preview directory refused.".to_owned());
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    if meta.uid() != rustix::process::getuid().as_raw() {
                        return Err(
                            "Unowned or symlinked GitHub preview directory refused.".to_owned()
                        );
                    }
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(path)
                    .map_err(|e| format!("failed to create {}: {e}", path.display()))?;
            }
            Err(err) => return Err(format!("failed to stat {}: {err}", path.display())),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))
                .map_err(|e| format!("failed to set mode on {}: {e}", path.display()))?;
        }
        Ok(())
    }

    /// Validates and reads an opened regular file without following symlinks or blocking on FIFOs.
    pub fn regular_file(path: &Path) -> Result<String, String> {
        #[cfg(unix)]
        let mut file = {
            use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
            let opened = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path);
            let file = match opened {
                Ok(f) => f,
                Err(err) if matches!(err.raw_os_error(), Some(libc::ELOOP | libc::ENXIO)) => {
                    return Err("Unowned or symlinked GitHub preview file refused.".to_owned());
                }
                Err(err) => return Err(format!("failed to open {}: {err}", path.display())),
            };
            let meta = file
                .metadata()
                .map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
            if !meta.is_file() || meta.uid() != rustix::process::getuid().as_raw() {
                return Err("Unowned or symlinked GitHub preview file refused.".to_owned());
            }
            file
        };
        #[cfg(not(unix))]
        let mut file = {
            let meta = fs::symlink_metadata(path)
                .map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err("Unowned or symlinked GitHub preview file refused.".to_owned());
            }
            OpenOptions::new()
                .read(true)
                .open(path)
                .map_err(|e| format!("failed to open {}: {e}", path.display()))?
        };

        let mut content = String::new();
        file.read_to_string(&mut content)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        Ok(content)
    }

    pub(super) fn json_file<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
        let source = regular_file(path)?;
        serde_json::from_str(&source)
            .map_err(|_| "Invalid private GitHub preview JSON record.".to_owned())
    }

    pub(super) fn git_environment() -> BTreeMap<String, String> {
        let mut env: BTreeMap<String, String> = super::local_ops::clean_environment()
            .into_iter()
            .filter(|(k, _)| {
                !matches!(
                    k.as_str(),
                    "GIT_DIR"
                        | "GIT_WORK_TREE"
                        | "GIT_INDEX_FILE"
                        | "GIT_COMMON_DIR"
                        | "GIT_OBJECT_DIRECTORY"
                        | "GIT_ALTERNATE_OBJECT_DIRECTORIES"
                        | "GIT_CONFIG"
                        | "GIT_TRACE"
                        | "GIT_CURL_VERBOSE"
                )
            })
            .collect();
        env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
        env
    }

    pub(super) fn runtime_environment() -> BTreeMap<String, String> {
        super::local_ops::clean_environment()
            .into_iter()
            .filter(|(k, _)| {
                !matches!(
                    k.as_str(),
                    "GH_TOKEN"
                        | "GITHUB_TOKEN"
                        | "GH_ENTERPRISE_TOKEN"
                        | "GITHUB_ENTERPRISE_TOKEN"
                        | "NODE_AUTH_TOKEN"
                        | "NPM_TOKEN"
                ) && !k.starts_with("GIT_")
            })
            .collect()
    }

    pub(super) fn resolve_migration_planner(checkout: &Path) -> Result<PathBuf, String> {
        if std::env::var("PORTAL_RUST_STORAGE_ONLY").ok().as_deref() == Some("1") {
            return Err(
                "Storage-only mode forbids SQL replay. Use a separate isolated rehearsal."
                    .to_owned(),
            );
        }
        if std::env::var("LUMINOVIA_INSTALLED_READER").ok().as_deref() == Some("1") {
            let binary = PathBuf::from("/opt/luminovia-recovery/bin/migration-history");
            let meta = fs::symlink_metadata(&binary)
                .map_err(|_| "unsafe_installed_recovery_planner".to_owned())?;
            if !meta.is_file() || meta.file_type().is_symlink() {
                return Err("unsafe_installed_recovery_planner".to_owned());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.uid() != 0 || (meta.mode() & 0o022) != 0 || (meta.mode() & 0o100) == 0 {
                    return Err("unsafe_installed_recovery_planner".to_owned());
                }
            }
            return Ok(binary);
        }
        let crate_dir = checkout.join("scripts/revamp/migration-history");
        let target_dir = crate_dir.join("target");
        let status = Command::new("cargo")
            .args([
                "build",
                "--locked",
                "--offline",
                "--quiet",
                "--bin",
                "migration-history",
                "--manifest-path",
            ])
            .arg(crate_dir.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(&target_dir)
            .current_dir(checkout)
            .env("CARGO_PROFILE_DEV_DEBUG", "0")
            .env("CARGO_INCREMENTAL", "0")
            .env("CARGO_BUILD_JOBS", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|_| "academy_migration_planner_required".to_owned())?;
        if !status.success() {
            return Err("academy_migration_planner_required".to_owned());
        }
        #[cfg(windows)]
        let bin = target_dir.join("debug/migration-history.exe");
        #[cfg(not(windows))]
        let bin = target_dir.join("debug/migration-history");
        Ok(bin)
    }

    pub(super) fn extract_major_version(config: &str) -> Option<String> {
        for line in config.lines() {
            if let Some(after) = line.strip_prefix("major_version")
                && let Some(rhs) = after.trim_start().strip_prefix('=')
            {
                let digits: String = rhs
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if !digits.is_empty() {
                    return Some(digits);
                }
            }
        }
        None
    }
}
pub mod runtime_guard;
pub mod runtime_pr_preview;
pub mod runtime_test;
pub mod runtime_test_browser {
    //! Browser acceptance stages for the isolated QA runner.
    //!
    //! Ported from `scripts/runtime-test.mjs`.

    use super::local_ops::read_env_file;
    use super::runtime_test_config::{frontend_tool_bin, program_name};
    use super::runtime_test_snapshot::assert_local_qa_memory;
    use super::runtime_test_stages::{DEFAULT_TIMEOUT, RunnerContext};
    use std::time::Duration;

    pub(super) async fn run_browser_stages(
        ctx: &RunnerContext,
        browser_projects: &[String],
    ) -> Result<(), String> {
        assert_local_qa_memory(2)?;
        let ci = std::env::var("CI").ok().as_deref() == Some("true");
        let install_deps = ci
            && std::env::var("PORTAL_BROWSER_SYSTEM_DEPS_READY")
                .ok()
                .as_deref()
                != Some("1");
        let frontend_dir = ctx.scratch.join("frontend");
        let playwright = frontend_tool_bin(&ctx.scratch, "playwright");

        let mut install_args = vec!["install".into()];
        if install_deps {
            install_args.push("--with-deps".into());
        }
        install_args.push("chromium".into());
        ctx.step_in(
            "Install test browsers",
            &frontend_dir,
            &playwright,
            &install_args,
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;

        let mut mocked_args = vec!["test".into()];
        let mut academy_args = vec![
            "test".into(),
            "-c".into(),
            "playwright.academy.config.ts".into(),
        ];
        for project in browser_projects {
            let names: &[&str] = match project.as_str() {
                "desktop-chromium" => &["light-1440", "dark-1440"],
                "mobile-chromium" => &["light-390", "dark-390"],
                _ => &[],
            };
            for name in names {
                mocked_args.push("--project".into());
                mocked_args.push((*name).to_owned());
                academy_args.push("--project".into());
                academy_args.push((*name).to_owned());
            }
        }
        ctx.step_in(
            "Mocked Nuxt portal browser acceptance",
            &frontend_dir,
            &playwright,
            &mocked_args,
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
        ctx.step_in(
            "Mocked Nuxt Academy browser acceptance",
            &frontend_dir,
            &playwright,
            &academy_args,
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;

        let app_timeout = Duration::from_secs(65 * 60 * browser_projects.len() as u64);
        ctx.browser_stage(
            "application",
            "Live multi-role Nuxt browser acceptance",
            &["roles.spec.ts".into()],
            &[],
            app_timeout,
            browser_projects,
        )
        .await?;

        let public_env = read_env_file(&ctx.scratch.join(".env.local"));
        let mut build_env = Vec::new();
        if let Some(url) = public_env.get("VITE_SUPABASE_URL") {
            build_env.push(("VITE_SUPABASE_URL".into(), url.clone()));
        }
        if let Some(url) = public_env
            .get("NUXT_PUBLIC_SUPABASE_URL")
            .or_else(|| public_env.get("VITE_SUPABASE_URL"))
        {
            build_env.push(("NUXT_PUBLIC_SUPABASE_URL".into(), url.clone()));
        }
        if let Some(key) = public_env.get("VITE_SUPABASE_PUBLISHABLE_KEY") {
            build_env.push(("VITE_SUPABASE_PUBLISHABLE_KEY".into(), key.clone()));
        }
        if let Some(key) = public_env
            .get("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY")
            .or_else(|| public_env.get("VITE_SUPABASE_PUBLISHABLE_KEY"))
        {
            build_env.push(("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".into(), key.clone()));
        }
        build_env.push(("NUXT_IGNORE_LOCK".into(), "1".into()));
        build_env.push(("NUXT_BUILD_DIR".into(), ".nuxt-prod-build".into()));
        ctx.step(
            "Production build",
            &program_name("npm"),
            &["run".into(), "build".into()],
            &build_env,
            DEFAULT_TIMEOUT,
        )
        .await?;

        ctx.step(
            "Start built Nuxt preview",
            &ctx.ops_exe,
            &["--runtime-test-preview".into(), "start".into()],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;

        let preview_env = vec![("E2E_BASE_URL".into(), "http://127.0.0.1:4273".into())];
        ctx.browser_stage(
            "pwa",
            "Built Nuxt static preview and cache boundaries",
            &["static-preview.spec.ts".into()],
            &preview_env,
            DEFAULT_TIMEOUT,
            browser_projects,
        )
        .await?;
        Ok(())
    }
}
pub mod runtime_test_config {
    //! Source fingerprinting, config rewriting, and binary helpers for isolated QA.
    //!
    //! Ported from `scripts/runtime-test.mjs`.

    use super::runtime_test_lock::allocate_test_service_ports;
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::path::{Path, PathBuf};

    pub(super) fn tool_bin(root: &Path, name: &str) -> PathBuf {
        #[cfg(windows)]
        let path = root.join("node_modules/.bin").join(format!("{name}.cmd"));
        #[cfg(not(windows))]
        let path = root.join("node_modules/.bin").join(name);
        if path.exists() {
            path
        } else {
            PathBuf::from(name)
        }
    }

    pub(super) fn frontend_tool_bin(root: &Path, name: &str) -> PathBuf {
        #[cfg(windows)]
        let path = root
            .join("frontend/node_modules/.bin")
            .join(format!("{name}.cmd"));
        #[cfg(not(windows))]
        let path = root.join("frontend/node_modules/.bin").join(name);
        if path.exists() {
            path
        } else {
            PathBuf::from(name)
        }
    }

    pub(super) fn program_name(name: &str) -> PathBuf {
        #[cfg(windows)]
        if matches!(name, "npm" | "npx") {
            return PathBuf::from(format!("{name}.cmd"));
        }
        PathBuf::from(name)
    }

    /// Computes the deterministic SHA-256 fingerprint over the sanitized source tree.
    pub fn hash_source_tree(root: &Path) -> Result<String, String> {
        let mut hasher = Sha256::new();
        fn visit(dir: &Path, prefix: &str, hasher: &mut Sha256) -> Result<(), String> {
            let mut entries: Vec<_> = fs::read_dir(dir)
                .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("failed to iterate {}: {e}", dir.display()))?;
            entries.sort_by_key(|a| a.file_name());
            for entry in entries {
                let name_os = entry.file_name();
                let name = name_os.to_string_lossy();
                let rel = format!("{prefix}{name}");
                let path = entry.path();
                let meta = fs::symlink_metadata(&path)
                    .map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
                if meta.is_dir() {
                    visit(&path, &format!("{rel}/"), hasher)?;
                } else {
                    let bytes = fs::read(&path)
                        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
                    let header =
                        serde_json::to_string(&(&rel, bytes.len())).map_err(|e| e.to_string())?;
                    hasher.update(header.as_bytes());
                    hasher.update(b"\n");
                    hasher.update(&bytes);
                }
            }
            Ok(())
        }
        visit(root, "", &mut hasher)?;
        Ok(luminovia_domain::hex::encode_lower(&hasher.finalize()))
    }

    /// Rewrites `supabase/config.toml` for the isolated test stack.
    pub fn rewrite_test_supabase_config(
        raw: &str,
        project: &str,
        random_service_ports: bool,
    ) -> Result<String, String> {
        let base = raw.replace("543", "553").replace(":5173", ":5273");
        let mut out = Vec::new();
        let mut replaced_project = false;
        for line in base.split('\n') {
            if !replaced_project
                && let Some(after) = line.strip_prefix("project_id")
                && after.trim_start().starts_with('=')
            {
                out.push(format!("project_id = \"{project}\""));
                replaced_project = true;
                continue;
            }
            out.push(line.to_owned());
        }
        let config = out.join("\n");
        if random_service_ports {
            allocate_test_service_ports(&config).map_err(|e| e.to_string())
        } else {
            Ok(config)
        }
    }

    pub(super) fn collect_e2e_files(dir: &Path, stage: &str) -> Result<Vec<String>, String> {
        let mut files = Vec::new();
        fn walk(
            base: &Path,
            prefix: &str,
            stage: &str,
            out: &mut Vec<String>,
        ) -> Result<(), String> {
            let mut entries: Vec<_> = fs::read_dir(base)
                .map_err(|e| format!("failed to read {}: {e}", base.display()))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("failed to iterate {}: {e}", base.display()))?;
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let name = entry.file_name().to_string_lossy().into_owned();
                let rel = if prefix.is_empty() {
                    name
                } else {
                    format!("{prefix}/{name}")
                };
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, &rel, stage, out)?;
                } else if rel.ends_with(".spec.ts")
                    && (stage != "application") == (rel == "static-preview.spec.ts")
                {
                    out.push(rel);
                }
            }
            Ok(())
        }
        walk(dir, "", stage, &mut files)?;
        files.sort();
        Ok(files)
    }

    pub(super) fn is_valid_age_version(raw: &str) -> bool {
        let trimmed = raw.trim();
        let ver = trimmed.strip_prefix('v').unwrap_or(trimmed);
        let mut parts = ver.split('.');
        let (Some(major), Some(minor), Some(patch), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return false;
        };
        major == "1"
            && !minor.is_empty()
            && minor.bytes().all(|b| b.is_ascii_digit())
            && !patch.is_empty()
            && patch.bytes().all(|b| b.is_ascii_digit())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn rewrites_supabase_config_preserving_project_id_containing_port_prefix() {
            let raw = "project_id = \"luminovia-portal\"\n[api]\nport = 54321\n";
            let out =
                rewrite_test_supabase_config(raw, "luminovia-portal-test-97c54389", false).unwrap();
            assert_eq!(
                out,
                "project_id = \"luminovia-portal-test-97c54389\"\n[api]\nport = 55321\n"
            );
        }

        #[test]
        fn hashes_source_tree_deterministically() {
            let dir = tempfile::tempdir().unwrap();
            let src = dir.path().join("source.fixture.ts");
            let bytes = b"export const fictionalSource = true;\n";
            fs::write(&src, bytes).unwrap();
            let actual = hash_source_tree(dir.path()).unwrap();
            let mut h = Sha256::new();
            h.update(format!(r#"["source.fixture.ts",{}]"#, bytes.len()).as_bytes());
            h.update(b"\n");
            h.update(bytes);
            assert_eq!(actual, luminovia_domain::hex::encode_lower(&h.finalize()));
        }

        #[test]
        fn validates_age_1x_versions() {
            assert!(is_valid_age_version("v1.3.2\n"));
            assert!(is_valid_age_version("1.2.0"));
            assert!(!is_valid_age_version("v2.0.0"));
            assert!(!is_valid_age_version("1.2"));
        }
    }
}
pub mod runtime_test_evidence;
pub mod runtime_test_exec;
pub mod runtime_test_lock;
pub mod runtime_test_phase {
    //! Explicit acceptance phases for independent, disposable CI runners.
    //!
    //! Ported from `scripts/runtime-test-phase.mjs`.

    use std::fmt;

    const STAGES: [(&str, &str); 17] = [
        ("quality", "system"),
        ("runtime", "system"),
        ("coverage", "system"),
        ("audit", "system"),
        ("edge", "system"),
        ("operational", "system"),
        ("startup", "shared"),
        ("retention", "shared"),
        ("seed", "shared"),
        ("sql", "system"),
        ("api", "system"),
        ("invitation", "system"),
        ("chromium", "browser"),
        ("browser", "browser"),
        ("build", "browser"),
        ("pwa-start", "browser"),
        ("pwa", "browser"),
    ];

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum RuntimePhase {
        All,
        System,
        Browser,
    }

    impl RuntimePhase {
        pub const fn as_str(self) -> &'static str {
            match self {
                Self::All => "all",
                Self::System => "system",
                Self::Browser => "browser",
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PhasePlan {
        pub phase: RuntimePhase,
        pub system: bool,
        pub browser: bool,
        pub external_gates: Vec<String>,
        pub stages: Vec<String>,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PhasePlanError(&'static str);

    impl fmt::Display for PhasePlanError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }

    impl std::error::Error for PhasePlanError {}

    const USAGE_ERROR: &str = "Use no arguments, --phase all|system|browser, or --phase all|system --external-gates quality,coverage.";

    /// Validates the complete argument list before allocating locks or services.
    pub fn runtime_test_phase_plan(args: &[String]) -> Result<PhasePlan, PhasePlanError> {
        let (phase, external_gates) = match args {
            [] => (RuntimePhase::All, Vec::new()),
            [flag, val] if flag == "--phase" => {
                let parsed = match val.as_str() {
                    "all" => RuntimePhase::All,
                    "system" => RuntimePhase::System,
                    "browser" => RuntimePhase::Browser,
                    _ => return Err(PhasePlanError(USAGE_ERROR)),
                };
                (parsed, Vec::new())
            }
            [f1, v1, f2, v2]
                if f1 == "--phase"
                    && matches!(v1.as_str(), "all" | "system")
                    && f2 == "--external-gates"
                    && v2 == "quality,coverage" =>
            {
                let parsed = if v1 == "all" {
                    RuntimePhase::All
                } else {
                    RuntimePhase::System
                };
                (parsed, vec!["quality".to_owned(), "coverage".to_owned()])
            }
            _ => return Err(PhasePlanError(USAGE_ERROR)),
        };

        let stages = STAGES
            .iter()
            .filter(|&&(_, group)| {
                phase == RuntimePhase::All || group == "shared" || group == phase.as_str()
            })
            .filter(|&&(name, _)| !external_gates.iter().any(|g| g == name))
            .map(|&(name, _)| name.to_owned())
            .collect();

        Ok(PhasePlan {
            phase,
            system: phase != RuntimePhase::Browser,
            browser: phase != RuntimePhase::System,
            external_gates,
            stages,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::collections::BTreeSet;

        #[test]
        fn phase_plan_partitions_stages_and_rejects_invalid_args() {
            let expected = [
                "quality",
                "runtime",
                "coverage",
                "audit",
                "edge",
                "operational",
                "startup",
                "retention",
                "seed",
                "sql",
                "api",
                "invitation",
                "chromium",
                "browser",
                "build",
                "pwa-start",
                "pwa",
            ];
            assert_eq!(runtime_test_phase_plan(&[]).unwrap().stages, expected);
            assert_eq!(
                runtime_test_phase_plan(&["--phase".into(), "all".into()])
                    .unwrap()
                    .stages,
                expected
            );

            let system = runtime_test_phase_plan(&["--phase".into(), "system".into()]).unwrap();
            let delegated = runtime_test_phase_plan(&[
                "--phase".into(),
                "system".into(),
                "--external-gates".into(),
                "quality,coverage".into(),
            ])
            .unwrap();
            let complete_delegated = runtime_test_phase_plan(&[
                "--phase".into(),
                "all".into(),
                "--external-gates".into(),
                "quality,coverage".into(),
            ])
            .unwrap();
            let browser = runtime_test_phase_plan(&["--phase".into(), "browser".into()]).unwrap();

            assert!(system.system && !system.browser);
            assert!(system.external_gates.is_empty());
            assert_eq!(delegated.external_gates, ["quality", "coverage"]);
            assert!(!delegated.stages.contains(&"quality".to_owned()));
            assert!(!delegated.stages.contains(&"coverage".to_owned()));
            assert!(delegated.stages.contains(&"runtime".to_owned()));
            assert!(complete_delegated.stages.contains(&"browser".to_owned()));
            assert!(complete_delegated.stages.contains(&"pwa".to_owned()));
            assert!(!complete_delegated.stages.contains(&"quality".to_owned()));
            assert!(!browser.system && browser.browser);

            let shared: Vec<_> = system
                .stages
                .iter()
                .filter(|s| browser.stages.contains(s))
                .cloned()
                .collect();
            assert_eq!(shared, ["startup", "retention", "seed"]);

            let union: BTreeSet<_> = system
                .stages
                .iter()
                .chain(browser.stages.iter())
                .map(String::as_str)
                .collect();
            let expected_set: BTreeSet<_> = expected.into_iter().collect();
            assert_eq!(union, expected_set);

            for bad in [
                vec!["--phase".into()],
                vec!["--phase".into(), "unknown".into()],
                vec!["--phase=browser".into()],
                vec!["browser".into()],
                vec!["--phase".into(), "browser".into(), "extra".into()],
                vec![
                    "--phase".into(),
                    "system".into(),
                    "--phase".into(),
                    "browser".into(),
                ],
                vec![
                    "--phase".into(),
                    "browser".into(),
                    "--external-gates".into(),
                    "quality,coverage".into(),
                ],
                vec![
                    "--phase".into(),
                    "system".into(),
                    "--external-gates".into(),
                    "coverage".into(),
                ],
            ] {
                let err = runtime_test_phase_plan(&bad).unwrap_err();
                assert!(err.to_string().contains("Use no arguments"), "{bad:?}");
            }
        }
    }
}
pub mod runtime_test_preview;
pub mod runtime_test_snapshot;
pub mod runtime_test_stages;
pub mod scorm_browser_check;
pub mod scorm_host;
pub mod source_inventory;
pub mod sql_calculation_inventory;
pub mod ts_rpc_scan;
pub mod webhook_receiver;

use std::ffi::OsString;
use std::process::ExitCode;

pub const SUBCOMMANDS: &[&str] = &[
    "--local-env",
    "--local-bootstrap",
    "--local-credentials",
    "--local-reset",
    "--local-seed",
    "--local-admin-recovery",
    "--local-api-check",
    "--local-functions-ready",
    "--local-gateway",
    "--local-invite-check",
    "--local-preview-admin",
    "--admin-local-reset",
    "--portal",
    "--runtime-supervisor",
    "--local-check",
    "--persistence-check",
    "--prepare-database-template",
    "--academy-installation",
    "--academy-health",
    "--academy-browser-inventory",
    "--academy-browser-package",
    "--academy-check-public",
    "--academy-customer-draft",
    "--academy-host-preflight",
    "--academy-install-browser",
    "--academy-operator-bin",
    "--academy-rust-tool",
    "--academy-maintenance-bin",
    "--academy-plan",
    "--extract-git-archive",
    "--academy-registry-decide",
    "--academy-mail-profile",
    "--academy-target",
    "--academy-licence",
    "--academy-runtime-handoff",
    "--academy-runtime-config",
    "--academy-read-operator-input",
    "--academy-staging-plan",
    "--academy-course-material-http-check",
    "--academy-course-material-rehearsal",
    "--academy-swagger-http-check",
    "--import-job-pdfs",
    "--worker-dispatch",
    "--memory-pressure",
    "--runtime-test",
    "--runtime-test-preview",
    "--runtime-github",
    "--runtime-pr-preview",
    "--lti-browser-check",
    "--scorm-host",
    "--scorm-browser-check",
    "--caddy-check",
    "--course-catalogue",
    "--sql-calculation-inventory",
    "--native-rpc-catalogue",
    "--generate-api-reference",
    "--source-inventory",
    "--validate-portal-registry",
    "--example-academy-workflow",
    "--example-course-index",
    "--example-portal-plan",
    "--webhook-receiver",
    "complete-backup",
    "reset-live",
    "emit-log-partitioning",
];

fn print_usage() {
    eprintln!("Usage: luminovia-ops <subcommand> [args...]\n\nSubcommands:");
    for cmd in SUBCOMMANDS {
        eprintln!("  {cmd}");
    }
}

/// Dispatches CLI arguments (excluding argv[0]) to the matching operational subcommand.
pub async fn run(args: &[OsString]) -> ExitCode {
    let mut parsed = Vec::with_capacity(args.len());
    for arg in args {
        let Some(s) = arg.to_str() else {
            eprintln!("arguments must be valid UTF-8");
            return ExitCode::FAILURE;
        };
        parsed.push(s.to_owned());
    }

    let Some((cmd, rest)) = parsed.split_first() else {
        print_usage();
        return ExitCode::FAILURE;
    };

    if cmd == "--help" || cmd == "-h" {
        print_usage();
        return ExitCode::SUCCESS;
    }

    match cmd.as_str() {
        "--local-env" => local_ops::run_local_env(rest).await,
        "--local-bootstrap" => local_ops::run_local_bootstrap(rest).await,
        "--local-credentials" => local_ops::run_local_credentials(rest).await,
        "--local-reset" => local_ops::run_local_reset(rest).await,
        "--local-seed" => local_ops::run_local_seed(rest).await,
        "--local-admin-recovery" => local_ops::run_local_admin_recovery(rest).await,
        "--local-api-check" => local_ops::run_local_api_check(rest).await,
        "--local-functions-ready" => local_ops::run_local_functions_ready(rest).await,
        "--local-gateway" => local_gateway::run_local_gateway(rest).await,
        "--local-invite-check" => local_ops::run_local_invite_check(rest).await,
        "--local-preview-admin" => local_ops::run_local_preview_admin(rest).await,
        "--admin-local-reset" => admin_reset::run_admin_local_reset(rest).await,
        "--portal" => local_runtime::cli::run_portal(rest).await,
        "--runtime-supervisor" => local_runtime::supervisor::run_runtime_supervisor(rest).await,
        "--local-check" => local_runtime::check::run_local_check_cli(rest).await,
        "--persistence-check" => local_runtime::persistence::run_persistence_check(rest).await,
        "--prepare-database-template" => ops_db::run_prepare_database_template(rest).await,
        "--academy-installation" => local_ops::run_academy_installation(rest).await,
        "--academy-health" => local_ops::run_academy_health(rest).await,
        "--academy-browser-inventory" => academy_a::run_academy_browser_inventory(rest).await,
        "--academy-browser-package" => academy_a::run_academy_browser_package(rest).await,
        "--academy-check-public" => academy_a::run_academy_check_public(rest).await,
        "--academy-customer-draft" => academy_a::run_academy_customer_draft(rest).await,
        "--academy-host-preflight" => academy_a::run_academy_host_preflight(rest).await,
        "--academy-install-browser" => academy_a::run_academy_install_browser(rest).await,
        "--academy-operator-bin" => academy_cli_b::tools::run_academy_operator_bin(rest).await,
        "--academy-rust-tool" => academy_cli_b::tools::run_academy_rust_tool(rest).await,
        "--academy-maintenance-bin" => {
            academy_cli_b::tools::run_academy_maintenance_bin(rest).await
        }
        "--academy-plan" => academy_cli_b::tools::run_academy_plan_cli(rest).await,
        "--extract-git-archive" => academy_cli_b::tools::run_extract_git_archive(rest).await,
        "--academy-registry-decide" => {
            academy_cli_b::tools::run_academy_registry_decide(rest).await
        }
        "--academy-mail-profile" => academy_cli_b::tools::run_academy_mail_profile_cli(rest).await,
        "--academy-target" => academy_cli_b::tools::run_academy_target_cli(rest).await,
        "--academy-licence" => academy_cli_b::licence::run_academy_licence_cli(rest).await,
        "--academy-runtime-handoff" => {
            academy_cli_b::licence::run_academy_runtime_handoff_cli(rest).await
        }
        "--academy-runtime-config" => {
            academy_cli_b::runtime_config::run_academy_runtime_config_cli(rest).await
        }
        "--academy-read-operator-input" => {
            academy_cli_b::staging::run_academy_read_operator_input_cli(rest).await
        }
        "--academy-staging-plan" => {
            academy_cli_b::staging::run_academy_staging_plan_cli(rest).await
        }
        "--academy-course-material-http-check" => {
            academy_cli_b::rehearsal_http::run_course_material_http_check_cli(rest).await
        }
        "--academy-course-material-rehearsal" => {
            academy_cli_b::rehearsal::run_course_material_rehearsal_cli(rest).await
        }
        "--academy-swagger-http-check" => {
            academy_cli_b::rehearsal_swagger::run_swagger_http_check_cli(rest).await
        }
        "--import-job-pdfs" => pdf_import::run_import_job_pdfs(rest).await,
        "--worker-dispatch" => runtime_guard::run_worker_dispatch(rest).await,
        "--memory-pressure" => runtime_guard::run_memory_pressure(rest).await,
        "--runtime-test" => runtime_test::run_runtime_test(rest).await,
        "--runtime-test-preview" => runtime_test_preview::run_runtime_test_preview(rest).await,
        "--runtime-github" => runtime_github_cli::run_runtime_github(rest).await,
        "--runtime-pr-preview" => runtime_pr_preview::run_runtime_pr_preview(rest).await,
        "--lti-browser-check" => lti_browser_check::run_lti_browser_check(rest).await,
        "--scorm-host" => scorm_host::run_scorm_host(rest).await,
        "--scorm-browser-check" => scorm_browser_check::run_scorm_browser_check(rest).await,
        "--caddy-check" => caddy_check::run_caddy_check(rest).await,
        "--course-catalogue" => course_catalogue::run_course_catalogue(rest).await,
        "--sql-calculation-inventory" => {
            sql_calculation_inventory::run_sql_calculation_inventory(rest).await
        }
        "--native-rpc-catalogue" => api_catalogue::run_native_rpc_catalogue(rest).await,
        "--generate-api-reference" => api_reference::run_generate_api_reference(rest).await,
        "--source-inventory" => source_inventory::run_source_inventory(rest).await,
        "--validate-portal-registry" => source_inventory::run_validate_portal_registry(rest).await,
        "--example-academy-workflow" => examples_cli::run_example_academy_workflow(rest).await,
        "--example-course-index" => examples_cli::run_example_course_index(rest).await,
        "--example-portal-plan" => examples_cli::run_example_portal_plan(rest).await,
        "--webhook-receiver" => webhook_receiver::run_webhook_receiver(rest).await,
        #[cfg(target_os = "linux")]
        "complete-backup" => crate::maintenance::complete_backup::run_cli(rest).await,
        #[cfg(target_os = "linux")]
        "reset-live" => crate::maintenance::reset_live::run_cli(rest).await,
        "emit-log-partitioning" => {
            if !rest.is_empty() {
                eprintln!("emit-log-partitioning takes no arguments");
                return ExitCode::FAILURE;
            }
            match crate::maintenance::log_partitioning_dao::run() {
                Ok(()) => ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("{message}");
                    ExitCode::FAILURE
                }
            }
        }
        other => {
            eprintln!("unknown subcommand: {other}");
            print_usage();
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn help_and_unknown_subcommand_return_expected_exit_codes() {
        assert_eq!(run(&[OsString::from("--help")]).await, ExitCode::SUCCESS);
        assert_eq!(run(&[]).await, ExitCode::FAILURE);
        assert_eq!(
            run(&[OsString::from("--nonexistent")]).await,
            ExitCode::FAILURE
        );
        assert!(SUBCOMMANDS.len() >= 16);
    }
}
