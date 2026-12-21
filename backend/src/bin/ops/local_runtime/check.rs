//! Fast local source acceptance for `./portal check`, without starting services.
//!
//! Ported from `scripts/runtime-local-check.mjs` and `scripts/runtime-local-check.test.mjs`.

use super::command::{CommandOptions, run_command};
use super::helpers::{clean_environment, ensure_dependencies};
use super::qa_memory::{assert_local_qa_memory, local_qa_temp_root};
use super::{RuntimeError, RuntimeErrorKind};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// One repository gate step executed sequentially by `run_local_check`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckStep {
    pub label: String,
    pub file: String,
    pub args: Vec<String>,
}

fn npm_program() -> &'static str {
    #[cfg(windows)]
    {
        "npm.cmd"
    }
    #[cfg(not(windows))]
    {
        "npm"
    }
}

fn npx_program() -> &'static str {
    #[cfg(windows)]
    {
        "npx.cmd"
    }
    #[cfg(not(windows))]
    {
        "npx"
    }
}

/// Returns the ordered list of `./portal check` gates.
pub fn local_check_steps() -> Vec<CheckStep> {
    let npm = npm_program().to_owned();
    let npx = npx_program().to_owned();
    vec![
        CheckStep {
            label: "Typecheck".to_owned(),
            file: npm.clone(),
            args: vec!["run".to_owned(), "typecheck".to_owned()],
        },
        CheckStep {
            label: "Lint".to_owned(),
            file: npm.clone(),
            args: vec!["run".to_owned(), "lint".to_owned()],
        },
        CheckStep {
            label: "Source formatting".to_owned(),
            file: npm.clone(),
            args: vec!["run".to_owned(), "format:check".to_owned()],
        },
        CheckStep {
            label: "GitHub configuration formatting".to_owned(),
            file: npx,
            args: vec![
                "--no-install".to_owned(),
                "prettier".to_owned(),
                "--check".to_owned(),
                ".github".to_owned(),
            ],
        },
        CheckStep {
            label: "Code quality".to_owned(),
            file: npm.clone(),
            args: vec!["run".to_owned(), "check:integrity".to_owned()],
        },
        CheckStep {
            label: "Tests and coverage".to_owned(),
            file: npm.clone(),
            args: vec!["run".to_owned(), "test:coverage".to_owned()],
        },
        CheckStep {
            label: "Build".to_owned(),
            file: npm,
            args: vec!["run".to_owned(), "build:quality".to_owned()],
        },
    ]
}

/// Runs existing repository gates sequentially with injectable memory, dependency, and command runners.
pub async fn run_local_check_with<FMem, FEnsure, FutEnsure, FRun, FutRun, FRep>(
    checkout: &Path,
    check_memory: FMem,
    ensure: FEnsure,
    mut run: FRun,
    mut report: FRep,
) -> Result<(), RuntimeError>
where
    FMem: FnOnce() -> Result<PathBuf, RuntimeError>,
    FEnsure: FnOnce() -> FutEnsure,
    FutEnsure: Future<Output = Result<(), RuntimeError>>,
    FRun: FnMut(String, Vec<String>, PathBuf, Vec<(String, String)>, Duration) -> FutRun,
    FutRun: Future<Output = Result<(), RuntimeError>>,
    FRep: FnMut(&str),
{
    let temporary = check_memory()?;
    let tmp_str = temporary.to_string_lossy().into_owned();
    ensure().await?;

    for step in local_check_steps() {
        report(&format!("Local check: {}", step.label));
        let mut extra = vec![("TMPDIR", tmp_str.as_str())];
        if step.label == "Build" {
            extra.push(("VITE_SUPABASE_URL", "https://local-check.example.invalid"));
            extra.push((
                "VITE_SUPABASE_PUBLISHABLE_KEY",
                "sb_publishable_local_check_fictional_build_only",
            ));
            extra.push((
                "NUXT_PUBLIC_SUPABASE_URL",
                "https://local-check.example.invalid",
            ));
            extra.push((
                "NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
                "sb_publishable_local_check_fictional_build_only",
            ));
        }
        let env = clean_environment(&extra);
        run(
            step.file,
            step.args,
            checkout.to_path_buf(),
            env,
            Duration::from_secs(600),
        )
        .await?;
    }

    report(
        "Local source, test and build checks passed. For database/API/browser checks: ./portal test.",
    );
    Ok(())
}

/// Executes `./portal check` against `checkout`.
pub async fn run_local_check(checkout: &Path) -> Result<(), RuntimeError> {
    run_local_check_with(
        checkout,
        || {
            assert_local_qa_memory(1.5)?;
            local_qa_temp_root()
        },
        || ensure_dependencies(checkout),
        |file, args, cwd, env, timeout| async move {
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let mut opts = CommandOptions::new(cwd, env);
            opts.timeout = timeout;
            run_command(Path::new(&file), &arg_refs, opts).await?;
            Ok(())
        },
        |msg| println!("{msg}"),
    )
    .await
}

/// CLI entrypoint for `--local-check`.
pub async fn run_local_check_cli(args: &[String]) -> std::process::ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-check");
        return std::process::ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("unknown --local-check option: {}", args[0]);
        return std::process::ExitCode::FAILURE;
    }
    let Ok(checkout) = std::env::current_dir() else {
        eprintln!(
            "{}",
            RuntimeError::new(RuntimeErrorKind::Io, "failed to read current directory")
        );
        return std::process::ExitCode::FAILURE;
    };
    match run_local_check(&checkout).await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    type CheckCall = (String, Vec<String>, PathBuf, Duration);
    type EnvCall = (Vec<String>, BTreeMap<String, String>);

    #[tokio::test(flavor = "current_thread")]
    async fn local_checks_await_setup_and_each_gate_sequentially() {
        let root = PathBuf::from("/fictional/checkout");
        let setup_complete = Rc::new(Cell::new(false));
        let active = Rc::new(Cell::new(false));
        let calls: Rc<std::cell::RefCell<Vec<CheckCall>>> =
            Rc::new(std::cell::RefCell::new(Vec::new()));

        let sc = setup_complete.clone();
        let act = active.clone();
        let calls_ref = calls.clone();

        run_local_check_with(
            &root,
            || Ok(PathBuf::from("/var/tmp")),
            move || async move {
                tokio::task::yield_now().await;
                sc.set(true);
                Ok(())
            },
            move |file, args, cwd, _env, timeout| {
                let sc = setup_complete.clone();
                let act = act.clone();
                let calls_ref = calls_ref.clone();
                async move {
                    assert!(sc.get(), "dependency setup must finish before a gate");
                    assert!(!act.get(), "gates must not execute concurrently");
                    act.set(true);
                    tokio::task::yield_now().await;
                    calls_ref.borrow_mut().push((file, args, cwd, timeout));
                    act.set(false);
                    Ok(())
                }
            },
            |_| {},
        )
        .await
        .unwrap();

        let recorded = calls.borrow();
        assert_eq!(recorded.len(), 7);
        assert_eq!(recorded[0].1, vec!["run", "typecheck"]);
        assert_eq!(recorded[4].0, npm_program());
        assert_eq!(recorded[4].1, vec!["run", "check:integrity"]);
        assert_eq!(recorded[6].1, vec!["run", "build:quality"]);
        for (_, _, cwd, timeout) in recorded.iter() {
            assert_eq!(cwd, &root);
            assert_eq!(*timeout, Duration::from_secs(600));
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn failed_prerequisite_or_gate_stops_later_checks_and_success_report() {
        let root = PathBuf::from("/fictional/checkout");
        let executed = Rc::new(Cell::new(0usize));
        let ex_clone = executed.clone();
        let err = run_local_check_with(
            &root,
            || Ok(PathBuf::from("/var/tmp")),
            || async {
                Err(RuntimeError::new(
                    RuntimeErrorKind::Process,
                    "fictional gate failed",
                ))
            },
            move |_, _, _, _, _| {
                ex_clone.set(ex_clone.get() + 1);
                async { Ok(()) }
            },
            |_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.message, "fictional gate failed");
        assert_eq!(executed.get(), 0);

        let reports = Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let calls = Rc::new(std::cell::RefCell::new(Vec::<Vec<String>>::new()));
        let calls_ref = calls.clone();
        let reports_ref = reports.clone();
        let err = run_local_check_with(
            &root,
            || Ok(PathBuf::from("/var/tmp")),
            || async { Ok(()) },
            move |_, args, _, _, _| {
                let calls_ref = calls_ref.clone();
                async move {
                    let is_cov = args.iter().any(|a| a == "test:coverage");
                    calls_ref.borrow_mut().push(args);
                    if is_cov {
                        return Err(RuntimeError::new(
                            RuntimeErrorKind::Process,
                            "fictional gate failed",
                        ));
                    }
                    Ok(())
                }
            },
            move |msg| reports_ref.borrow_mut().push(msg.to_owned()),
        )
        .await
        .unwrap_err();
        assert_eq!(err.message, "fictional gate failed");
        assert_eq!(calls.borrow().len(), 6);
        assert!(
            !calls
                .borrow()
                .iter()
                .any(|a| a.iter().any(|s| s == "build:quality"))
        );
        assert!(!reports.borrow().iter().any(|m| m.contains("passed")));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn backend_environment_is_removed_and_build_receives_synthetic_public_config() {
        // Test `clean_environment` directly alongside `run_local_check_with` without mutating global env concurrently.
        let calls: Rc<std::cell::RefCell<Vec<EnvCall>>> =
            Rc::new(std::cell::RefCell::new(Vec::new()));
        let calls_ref = calls.clone();

        run_local_check_with(
            Path::new("/fictional/checkout"),
            || Ok(PathBuf::from("/var/tmp")),
            || async { Ok(()) },
            move |_, args, _, env, _| {
                let map: BTreeMap<String, String> = env.into_iter().collect();
                calls_ref.borrow_mut().push((args, map));
                async { Ok(()) }
            },
            |_| {},
        )
        .await
        .unwrap();

        for (args, env) in calls.borrow().iter() {
            assert!(!env.contains_key("SUPABASE_SERVICE_ROLE_KEY"));
            assert!(!env.contains_key("DATABASE_URL"));
            assert!(!env.contains_key("PORTAL_PROJECT_ID"));
            if args.iter().any(|a| a == "build:quality") {
                assert_eq!(
                    env.get("VITE_SUPABASE_URL").map(String::as_str),
                    Some("https://local-check.example.invalid")
                );
                assert_eq!(
                    env.get("VITE_SUPABASE_PUBLISHABLE_KEY").map(String::as_str),
                    Some("sb_publishable_local_check_fictional_build_only")
                );
                assert_eq!(
                    env.get("NUXT_PUBLIC_SUPABASE_URL").map(String::as_str),
                    Some("https://local-check.example.invalid")
                );
                assert_eq!(
                    env.get("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY")
                        .map(String::as_str),
                    Some("sb_publishable_local_check_fictional_build_only")
                );
            } else {
                assert!(!env.contains_key("VITE_SUPABASE_URL"));
                assert!(!env.contains_key("VITE_SUPABASE_PUBLISHABLE_KEY"));
                assert!(!env.contains_key("NUXT_PUBLIC_SUPABASE_URL"));
                assert!(!env.contains_key("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY"));
            }
        }
    }
}
