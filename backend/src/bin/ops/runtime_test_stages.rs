//! System and browser stage execution for the isolated QA runner.
//!
//! Ported from `scripts/runtime-test.mjs`.

use super::local_ops::{private_directory, private_write};
use super::runtime_test_config::{collect_e2e_files, is_valid_age_version, program_name};
use super::runtime_test_evidence::{browser_acceptance, browser_failure, browser_plan};
use super::runtime_test_exec::run_command;
use super::runtime_test_phase::PhasePlan;
use super::runtime_test_snapshot::run_bounded;
use luminovia_backend::sysutil::now_utc_iso;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, watch};

pub(super) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(1200);
const DB_TIMEOUT: Duration = Duration::from_secs(2400);

pub(super) struct EvidenceStore {
    pub(super) path: PathBuf,
    pub(super) data: Value,
}

impl EvidenceStore {
    pub(super) fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&self.data).map_err(|e| e.to_string())?;
        private_write(&self.path, &(text + "\n"))
    }
}

pub(super) struct RunnerContext {
    pub(super) scratch: PathBuf,
    pub(super) env: BTreeMap<String, String>,
    pub(super) cancel_rx: watch::Receiver<bool>,
    pub(super) evidence: Arc<Mutex<EvidenceStore>>,
    pub(super) ops_exe: PathBuf,
}

impl RunnerContext {
    pub(super) async fn step(
        &self,
        label: &str,
        file: &Path,
        args: &[String],
        extra_env: &[(String, String)],
        timeout: Duration,
    ) -> Result<String, String> {
        println!("\n[TEST] {label}");
        let cmd_name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.to_string_lossy().into_owned());
        let mut cmd_list = Vec::with_capacity(1 + args.len());
        cmd_list.push(cmd_name);
        cmd_list.extend(args.iter().cloned());

        let idx = {
            let mut store = self.evidence.lock().await;
            let stages = store.data["stages"]
                .as_array_mut()
                .ok_or("invalid stages")?;
            let index = stages.len();
            stages.push(json!({
                "label": label,
                "command": cmd_list,
                "status": "running",
                "startedAt": now_utc_iso(),
            }));
            store.save()?;
            index
        };

        let mut merged = self.env.clone();
        for (k, v) in extra_env {
            merged.insert(k.clone(), v.clone());
        }

        let res = run_command(
            file,
            args,
            &self.scratch,
            &merged,
            timeout,
            false,
            Some(self.cancel_rx.clone()),
        )
        .await;

        let mut store = self.evidence.lock().await;
        if let Some(item) = store.data["stages"].get_mut(idx) {
            item["status"] = json!(if res.is_ok() { "passed" } else { "failed" });
            item["completedAt"] = json!(now_utc_iso());
        }
        let _ = store.save();
        res
    }

    pub(super) async fn run_portal_action(&self, action: &str) -> Result<String, String> {
        let cli = self.scratch.join("scripts/runtime-cli.mjs");
        let label = if action == "start" {
            "Start complete isolated services"
        } else {
            "Stop isolated services"
        };
        if cli.exists() {
            self.step(
                label,
                &program_name("node"),
                &["scripts/runtime-cli.mjs".into(), action.into()],
                &[],
                DEFAULT_TIMEOUT,
            )
            .await
        } else {
            self.step(
                label,
                &self.scratch.join("portal"),
                &[action.into()],
                &[],
                DEFAULT_TIMEOUT,
            )
            .await
        }
    }

    pub(super) async fn browser_stage(
        &self,
        stage: &str,
        label: &str,
        args: &[String],
        extra_env: &[(String, String)],
        timeout: Duration,
        projects: &[String],
    ) -> Result<(), String> {
        let dir = self.scratch.join(".local/browser").join(stage);
        private_directory(&dir)?;
        let expected_files = collect_e2e_files(&self.scratch.join("tests/e2e"), stage)?;
        let plan_path = dir.join("plan.json");

        let mut base_args = vec!["--no-install".into(), "playwright".into(), "test".into()];
        base_args.extend(args.iter().cloned());
        if projects.len() == 1 {
            base_args.push("--project".into());
            base_args.push(projects[0].clone());
        }
        let mut list_args = base_args.clone();
        list_args.push("--list".into());
        list_args.push("--reporter=json".into());

        let mut list_env = extra_env.to_vec();
        list_env.push(("PORTAL_BROWSER_STAGE".into(), stage.into()));
        list_env.push((
            "PLAYWRIGHT_JSON_OUTPUT_NAME".into(),
            plan_path.to_string_lossy().into_owned(),
        ));

        self.step(
            &format!("{label}: complete test selection"),
            &program_name("npx"),
            &list_args,
            &list_env,
            DEFAULT_TIMEOUT,
        )
        .await?;

        let plan_json: Value = serde_json::from_str(
            &fs::read_to_string(&plan_path)
                .map_err(|e| format!("failed to read Playwright plan: {e}"))?,
        )
        .map_err(|e| format!("invalid Playwright plan JSON: {e}"))?;
        let planned = browser_plan(&plan_json, &expected_files, projects)?;

        {
            let mut store = self.evidence.lock().await;
            store.data["browsers"][stage] = json!({
                "status": "planned",
                "planned": planned.len(),
                "files": expected_files,
            });
            store.save()?;
        }

        let mut exec_env = extra_env.to_vec();
        exec_env.push(("PORTAL_BROWSER_STAGE".into(), stage.into()));
        let exec_res = self
            .step(label, &program_name("npx"), &base_args, &exec_env, timeout)
            .await;

        let report_path = dir.join("report.json");
        match exec_res {
            Ok(_) => {
                let report: Value = serde_json::from_str(
                    &fs::read_to_string(&report_path)
                        .map_err(|e| format!("failed to read Playwright report: {e}"))?,
                )
                .map_err(|e| format!("invalid Playwright report JSON: {e}"))?;
                let accepted = browser_acceptance(&report, &planned)?;
                let mut store = self.evidence.lock().await;
                store.data["browsers"][stage] = accepted;
                store.save()?;
                Ok(())
            }
            Err(err) => {
                let mut store = self.evidence.lock().await;
                if let Ok(raw) = fs::read_to_string(&report_path)
                    && let Ok(report) = serde_json::from_str::<Value>(&raw)
                    && let Ok(mut failed_val) = browser_failure(&report)
                {
                    failed_val["planned"] = json!(planned.len());
                    store.data["browsers"][stage] = failed_val;
                } else {
                    store.data["browsers"][stage]["status"] = json!("failed");
                }
                let _ = store.save();
                Err(err)
            }
        }
    }
}

pub(super) async fn run_system_prechecks(
    ctx: &RunnerContext,
    phase: &PhasePlan,
) -> Result<(), String> {
    if !phase.external_gates.iter().any(|g| g == "quality") {
        ctx.step(
            "Lint",
            &program_name("npm"),
            &["run".into(), "lint".into()],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
        ctx.step(
            "TypeScript",
            &program_name("npm"),
            &["run".into(), "typecheck".into()],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
        ctx.step(
            "Formatting",
            &program_name("npm"),
            &["run".into(), "format:check".into()],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
        ctx.step(
            "GitHub configuration formatting",
            &program_name("npx"),
            &[
                "--no-install".into(),
                "prettier".into(),
                "--check".into(),
                ".github".into(),
            ],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
        if ctx
            .scratch
            .join("tests/frontend-checks/code-integrity.mjs")
            .exists()
        {
            ctx.step(
                "Code quality",
                &program_name("node"),
                &[
                    "tests/frontend-checks/code-integrity.mjs".into(),
                    "--exports".into(),
                ],
                &[],
                DEFAULT_TIMEOUT,
            )
            .await?;
        }
    }

    let mut runtime_tests: Vec<String> = Vec::new();
    for dir in ["scripts", "tests/frontend-checks"] {
        for entry in fs::read_dir(ctx.scratch.join(dir))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("runtime-") && name.ends_with(".test.mjs") {
                runtime_tests.push(format!("{dir}/{name}"));
            }
        }
    }
    runtime_tests.sort();
    if !runtime_tests.is_empty() {
        let mut args = vec![
            "--test".into(),
            "--test-skip-pattern=^delivered frontend source passes the static connection audit$"
                .into(),
        ];
        args.extend(runtime_tests);
        ctx.step(
            "Runtime security checks",
            &program_name("node"),
            &args,
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
    }

    if !phase.external_gates.iter().any(|g| g == "coverage") {
        ctx.step(
            "Unit and component tests and coverage",
            &program_name("npm"),
            &["run".into(), "test:coverage".into()],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
    }
    ctx.step(
        "Production dependencies",
        &program_name("npm"),
        &[
            "audit".into(),
            "--omit=dev".into(),
            "--audit-level=low".into(),
        ],
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;

    let hosting = ctx.scratch.join("deploy/hostinger");
    if hosting.join("backups").exists() {
        for (label, env_key, default_bin) in [
            ("age encryption tool", "AGE_TEST_BINARY", "age"),
            (
                "age key generation tool",
                "AGE_KEYGEN_TEST_BINARY",
                "age-keygen",
            ),
        ] {
            let bin = ctx
                .env
                .get(env_key)
                .map(String::as_str)
                .unwrap_or(default_bin);
            let version = ctx
                .step(
                    label,
                    Path::new(bin),
                    &["--version".into()],
                    &[],
                    DEFAULT_TIMEOUT,
                )
                .await?;
            if !is_valid_age_version(&version) {
                return Err(
                    "The encrypted-backup fixtures require a stable age 1.x tool version; verification stopped before crypto tests."
                        .to_owned(),
                );
            }
        }
    }
    if hosting.exists() {
        ctx.step(
            "Private self-hosted gateway routes",
            Path::new("cargo"),
            &[
                "run".into(),
                "--locked".into(),
                "--manifest-path".into(),
                "backend/Cargo.toml".into(),
                "--features".into(),
                "finance-db".into(),
                "--example".into(),
                "selfhost_check".into(),
                "--".into(),
                "--gateway-routing".into(),
            ],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
        ctx.step(
            "Caddy access and private boundaries",
            &ctx.ops_exe,
            &["--caddy-check".into()],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
        if hosting.join("backups").exists() {
            ctx.step(
                "Complete encrypted PostgreSQL and file recovery",
                Path::new("cargo"),
                &[
                    "test".into(),
                    "--locked".into(),
                    "--manifest-path".into(),
                    "backend/Cargo.toml".into(),
                    "--features".into(),
                    "finance-db,calendar-api".into(),
                    "--bin".into(),
                    "luminovia-maintenance".into(),
                ],
                &[],
                DEFAULT_TIMEOUT,
            )
            .await?;
        }
    }
    Ok(())
}

pub(super) async fn run_system_stack_stages(
    ctx: &mut RunnerContext,
    run_id: &str,
) -> Result<(), String> {
    let template_name = format!("portal_test_template_{run_id}");
    ctx.env
        .insert("PORTAL_TEST_DB_TEMPLATE".into(), template_name.clone());
    if ctx
        .scratch
        .join("scripts/testing/prepare-database-template.mjs")
        .exists()
    {
        ctx.step(
            "Create one isolated migration snapshot for PostgreSQL fixtures",
            &program_name("node"),
            &["scripts/testing/prepare-database-template.mjs".into()],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
    }
    ctx.step(
        "PostgreSQL, RLS and 50 concurrent claims",
        &program_name("npm"),
        &["run".into(), "test:db".into(), "--".into(), "--core".into()],
        &[("PORTAL_TEST_DB_TEMPLATE".into(), template_name)],
        DB_TIMEOUT,
    )
    .await?;

    let mut db_suites: Vec<String> = fs::read_dir(ctx.scratch.join("scripts"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.ends_with("-db-tests.mjs").then_some(name)
        })
        .collect();
    db_suites.sort();
    if !db_suites.is_empty() {
        let max_workers = if std::env::var("CI").ok().as_deref() == Some("true") {
            4
        } else {
            2
        };
        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let workers = max_workers.min(cpus).max(1);
        let ctx_ref = Arc::new(ctx.env.clone());
        let scratch = ctx.scratch.clone();
        let cancel_rx = ctx.cancel_rx.clone();
        run_bounded(db_suites, workers, move |script| {
            let env = ctx_ref.clone();
            let scratch = scratch.clone();
            let cancel = cancel_rx.clone();
            async move {
                println!("\n[TEST] Additional SQL security cases {script}");
                run_command(
                    &program_name("node"),
                    &[format!("scripts/{script}")],
                    &scratch,
                    &env,
                    DEFAULT_TIMEOUT,
                    false,
                    Some(cancel),
                )
                .await
                .map(|_| ())
            }
        })
        .await?;
    }

    let mut api_suites: Vec<String> = fs::read_dir(ctx.scratch.join("scripts"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.ends_with("-api-check.mjs").then_some(name)
        })
        .collect();
    api_suites.sort();
    for script in api_suites {
        ctx.step(
            &format!("Real API {script}"),
            &program_name("node"),
            &[format!("scripts/{script}")],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
    }

    ctx.step(
        "Local QA load safeguards",
        Path::new("cargo"),
        &[
            "test".into(),
            "--locked".into(),
            "--manifest-path".into(),
            "backend/Cargo.toml".into(),
            "--features".into(),
            "finance-db".into(),
            "--example".into(),
            "qa_load".into(),
        ],
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;
    if std::env::var("LUMINOVIA_QA_LOAD_SESSIONS").is_ok() {
        ctx.step(
            "Owned QA load measurement",
            Path::new("cargo"),
            &[
                "run".into(),
                "--locked".into(),
                "--manifest-path".into(),
                "backend/Cargo.toml".into(),
                "--features".into(),
                "finance-db".into(),
                "--example".into(),
                "qa_load".into(),
            ],
            &[],
            DEFAULT_TIMEOUT,
        )
        .await?;
    } else {
        println!(
            "QA load exercise disabled. Set LUMINOVIA_QA_LOAD_SESSIONS to 15 or 25 to measure the owned stack."
        );
    }
    ctx.step(
        "Real invitation and Mailpit",
        &ctx.ops_exe,
        &["--local-invite-check".into()],
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;
    Ok(())
}
