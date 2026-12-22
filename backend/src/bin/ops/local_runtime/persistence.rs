//! Checks real password Auth, profile, calendar, and Storage persistence across stop/restart.
//!
//! Ported from `scripts/runtime-persistence-check.mjs`.

use super::super::local_ops::{self, new_uuid_v4, project_config, read_env_file};
use super::command::{CommandOptions, run_command};
use super::helpers::clean_environment;
use super::persistence_probe::{ApiCtx, ProbeFixture, ProbeState, run_probe_body};
use super::{RuntimeError, RuntimeErrorKind};
use reqwest::{Client, Method};
use serde_json::{Value, json};
use std::future::Future;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

/// Validates that `.env.test.local` targets the local checkout stack in `supabase/config.toml`.
pub fn validate_persistence_target(
    checkout: &Path,
) -> Result<(String, String, String, String), RuntimeError> {
    let env = read_env_file(&checkout.join(".env.test.local"));
    let config =
        project_config(checkout).map_err(|e| RuntimeError::new(RuntimeErrorKind::Config, e))?;
    let supa_url = env
        .get("SUPABASE_URL")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| RuntimeError::new(RuntimeErrorKind::Config, "Missing SUPABASE_URL"))?
        .clone();
    let parsed = local_ops::local_url(&supa_url, "SUPABASE_URL").map_err(|_| {
        RuntimeError::new(
            RuntimeErrorKind::Config,
            "Persistence checks require this checkout local stack",
        )
    })?;
    if parsed.port_or_known_default() != Some(config.api) {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Config,
            "Persistence checks require this checkout local stack",
        ));
    }
    let service_key = env
        .get("SUPABASE_SERVICE_ROLE_KEY")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            RuntimeError::new(
                RuntimeErrorKind::Config,
                "Missing SUPABASE_SERVICE_ROLE_KEY",
            )
        })?
        .clone();
    let anon_key = env
        .get("SUPABASE_ANON_KEY")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| RuntimeError::new(RuntimeErrorKind::Config, "Missing SUPABASE_ANON_KEY"))?
        .clone();
    let e2e_password = env.get("E2E_PASSWORD").cloned().unwrap_or_default();
    Ok((supa_url, service_key, anon_key, e2e_password))
}

/// Runs the persistence check against `checkout` with an injectable ops runner.
pub async fn run_persistence_check_with<FRun, FutRun>(
    checkout: &Path,
    mut run_ops: FRun,
) -> Result<(), RuntimeError>
where
    FRun: FnMut(Vec<String>) -> FutRun,
    FutRun: Future<Output = Result<(), RuntimeError>>,
{
    let (url, service_key, anon_key, initial_pw) = validate_persistence_target(checkout)?;
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Http, e.to_string()))?;
    let service = ApiCtx {
        client: client.clone(),
        base_url: url.clone(),
        api_key: service_key.clone(),
        bearer: service_key,
    };
    let anon = ApiCtx {
        client,
        base_url: url,
        api_key: anon_key.clone(),
        bearer: anon_key,
    };

    let id = new_uuid_v4().map_err(|e| RuntimeError::new(RuntimeErrorKind::InvalidInput, e))?;
    let bucket = format!("portal-persistence-{id}");
    let payload = format!("Luminovia persistent Storage marker {id}");
    let mut state = ProbeState {
        user_id: None,
        storage_created: false,
        fixture_profile: None,
        fixture_expertise: None,
    };

    let probe_res = run_probe_body(
        checkout,
        &service,
        &anon,
        ProbeFixture {
            initial_e2e_password: &initial_pw,
            id: &id,
            bucket: &bucket,
            payload: &payload,
        },
        &mut state,
        &mut run_ops,
    )
    .await;

    let mut cleanup_errors = Vec::new();
    if state.storage_created {
        if let Err(e) = service
            .json_req(
                Method::DELETE,
                &format!("/storage/v1/object/{bucket}"),
                Some(&json!({ "prefixes": ["marker.txt"] })),
                &[],
                "Remove own probe object",
            )
            .await
        {
            cleanup_errors.push(e.message);
        }
        if let Err(e) = service
            .json_req(
                Method::DELETE,
                &format!("/storage/v1/bucket/{bucket}"),
                None,
                &[],
                "Remove own probe bucket",
            )
            .await
        {
            cleanup_errors.push(e.message);
        }
    }

    if let Some(ref uid) = state.user_id {
        if let Err(e) = service
            .json_req(
                Method::DELETE,
                &format!("/rest/v1/personal_events?user_id=eq.{uid}"),
                None,
                &[],
                "Remove own probe appointment before Auth deletion",
            )
            .await
        {
            cleanup_errors.push(e.message);
        }
        if let Err(e) = service
            .json_req(
                Method::DELETE,
                &format!("/auth/v1/admin/users/{uid}"),
                None,
                &[],
                "Remove own temporary Auth account",
            )
            .await
        {
            cleanup_errors.push(e.message);
        }
    }

    if let Some(mut profile) = state.fixture_profile {
        if let Some(pid) = profile.get("id").and_then(Value::as_str).map(str::to_owned) {
            if let Some(obj) = profile.as_object_mut() {
                obj.remove("id");
            }
            if let Err(e) = service
                .json_req(
                    Method::PATCH,
                    &format!("/rest/v1/profiles?id=eq.{pid}"),
                    Some(&profile),
                    &[],
                    "Restore isolated fixture profile",
                )
                .await
            {
                cleanup_errors.push(e.message);
            }
        }
        if let Some(expertise) = state.fixture_expertise
            && !expertise.is_empty()
            && let Err(e) = service
                .json_req(
                    Method::POST,
                    "/rest/v1/lecturer_topics?on_conflict=user_id,topic_id",
                    Some(&Value::Array(expertise)),
                    &[("Prefer", "resolution=merge-duplicates,return=minimal")],
                    "Restore isolated fixture expertise",
                )
                .await
        {
            cleanup_errors.push(e.message);
        }
    }

    if let Err(probe_err) = probe_res {
        let mut details = vec![probe_err.message];
        details.extend(cleanup_errors);
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            format!(
                "Persistence probe or cleanup failed: {}",
                details.join("; ")
            ),
        ));
    }
    if !cleanup_errors.is_empty() {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            format!(
                "Persistence probe or cleanup failed: {}",
                cleanup_errors.join("; ")
            ),
        ));
    }

    println!("PASS: temporary persistence probe and fixture mutations fully cleaned.");
    Ok(())
}

/// CLI entrypoint for `--persistence-check`.
pub async fn run_persistence_check(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --persistence-check");
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("unknown --persistence-check option: {}", args[0]);
        return ExitCode::FAILURE;
    }
    let Ok(checkout) = std::env::current_dir() else {
        eprintln!("failed to read cwd");
        return ExitCode::FAILURE;
    };
    let Ok(exe) = std::env::current_exe() else {
        eprintln!("failed to resolve current executable");
        return ExitCode::FAILURE;
    };
    let res = run_persistence_check_with(&checkout, |sub_args| {
        let exe = exe.clone();
        let checkout = checkout.clone();
        async move {
            let timeout = if sub_args.iter().any(|a| a == "restart") {
                Duration::from_secs(480)
            } else {
                Duration::from_secs(300)
            };
            let refs: Vec<&str> = sub_args.iter().map(String::as_str).collect();
            let mut opts = CommandOptions::new(checkout, clean_environment(&[]));
            opts.timeout = timeout;
            run_command(&exe, &refs, opts).await?;
            Ok(())
        }
    })
    .await;

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn validates_persistence_target_requires_matching_local_api_port() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("supabase")).unwrap();
        fs::write(
            dir.path().join("supabase/config.toml"),
            "project_id = \"luminovia-portal\"\n[api]\nport = 54321\n[db]\nport = 54322\n[local_smtp]\nport = 54324\n[auth]\nsite_url = \"http://127.0.0.1:5173\"\n",
        )
        .unwrap();

        fs::write(
            dir.path().join(".env.test.local"),
            "SUPABASE_URL=http://127.0.0.1:59999\nSUPABASE_SERVICE_ROLE_KEY=k\nSUPABASE_ANON_KEY=a\n",
        )
        .unwrap();
        assert!(validate_persistence_target(dir.path()).is_err());

        fs::write(
            dir.path().join(".env.test.local"),
            "SUPABASE_URL=https://remote.example.invalid:54321\nSUPABASE_SERVICE_ROLE_KEY=k\nSUPABASE_ANON_KEY=a\n",
        )
        .unwrap();
        assert!(validate_persistence_target(dir.path()).is_err());

        fs::write(
            dir.path().join(".env.test.local"),
            "SUPABASE_URL=http://127.0.0.1:54321\nSUPABASE_SERVICE_ROLE_KEY=k\nSUPABASE_ANON_KEY=a\nE2E_PASSWORD=pw\n",
        )
        .unwrap();
        let (url, sk, ak, pw) = validate_persistence_target(dir.path()).unwrap();
        assert_eq!(url, "http://127.0.0.1:54321");
        assert_eq!(sk, "k");
        assert_eq!(ak, "a");
        assert_eq!(pw, "pw");
    }
}
