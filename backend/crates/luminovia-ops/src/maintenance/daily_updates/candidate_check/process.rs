//! Subprocess wrappers, Docker helpers, and owned resource cleanup for candidate checks.

use super::{OWNERSHIP_LABEL, diagnostics};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

pub(super) struct ChildCommand<'a> {
    pub(super) file: &'a str,
    pub(super) args: &'a [String],
    pub(super) cwd: &'a Path,
    pub(super) env_map: &'a BTreeMap<String, String>,
    pub(super) input: Option<&'a str>,
    pub(super) timeout_ms: u64,
    pub(super) include_stderr: bool,
    pub(super) journal: bool,
    pub(super) secrets: &'a [String],
}

pub(super) async fn run_child(opts: ChildCommand<'_>) -> Result<String, String> {
    let ChildCommand {
        file,
        args,
        cwd,
        env_map,
        input,
        timeout_ms,
        include_stderr,
        journal,
        secrets,
    } = opts;
    let mut cmd = Command::new(file);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env_map)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn {file}: {e}"))?;
    if let Some(inp) = input
        && let Some(mut stdin) = child.stdin.take()
    {
        use tokio::io::AsyncWriteExt;
        stdin
            .write_all(inp.as_bytes())
            .await
            .map_err(|e| format!("Failed to write child stdin: {e}"))?;
        let _ = stdin.shutdown().await;
    }
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("Child stdout was not captured for {file}."))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| format!("Child stderr was not captured for {file}."))?;
    let out_cap = if journal {
        80 * 1024 * 1024
    } else {
        8 * 1024 * 1024
    };

    let fut = async {
        let read_out = async {
            let mut buf = Vec::new();
            let mut limited = (&mut stdout).take((out_cap + 1) as u64);
            limited
                .read_to_end(&mut buf)
                .await
                .map_err(|e| e.to_string())?;
            if journal && buf.len() > out_cap {
                return Err("Oversized migration journal.".to_owned());
            }
            if buf.len() > out_cap {
                buf = buf.split_off(buf.len() - out_cap);
            }
            Ok::<String, String>(String::from_utf8_lossy(&buf).into_owned())
        };
        let read_err = async {
            let mut buf = Vec::new();
            let mut limited = (&mut stderr).take((8 * 1024 * 1024 + 1) as u64);
            limited
                .read_to_end(&mut buf)
                .await
                .map_err(|e| e.to_string())?;
            Ok::<String, String>(String::from_utf8_lossy(&buf).into_owned())
        };
        let (out_res, err_res, status_res) = tokio::join!(read_out, read_err, child.wait());
        let out_str = out_res?;
        let err_str = err_res?;
        let status = status_res.map_err(|e| e.to_string())?;
        if status.success() {
            let combined = if include_stderr {
                format!("{err_str}\n{out_str}")
            } else {
                out_str
            };
            Ok(combined.trim().to_owned())
        } else if journal {
            Err("Migration journal read failed.".to_owned())
        } else {
            Err(diagnostics::candidate_command_failure(
                file, &err_str, &out_str, secrets,
            ))
        }
    };

    timeout(Duration::from_millis(timeout_ms), fut)
        .await
        .map_err(|_| format!("Command timed out: {file}"))?
}

pub(super) async fn run_compose(
    project: &str,
    scratch: &Path,
    compose_file: &Path,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
    extra: &[&str],
    timeout_ms: u64,
) -> Result<String, String> {
    let mut full = vec![
        "compose".to_owned(),
        "--project-name".to_owned(),
        project.to_owned(),
        "--project-directory".to_owned(),
        scratch.to_string_lossy().into_owned(),
        "-f".to_owned(),
        compose_file.to_string_lossy().into_owned(),
    ];
    full.extend(extra.iter().map(|s| (*s).to_owned()));
    run_child(ChildCommand {
        file: "docker",
        args: &full,
        cwd: scratch,
        env_map: environment,
        input: None,
        timeout_ms,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await
}

pub(super) async fn compose_ps_id(
    project: &str,
    scratch: &Path,
    compose_file: &Path,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
    service: &str,
    include_stopped: bool,
) -> Result<String, String> {
    let args: Vec<&str> = if include_stopped {
        vec!["ps", "--all", "-q", service]
    } else {
        vec!["ps", "-q", service]
    };
    run_compose(
        project,
        scratch,
        compose_file,
        environment,
        secrets,
        &args,
        30_000,
    )
    .await
}

pub(super) async fn inspect_owned_container(
    project: &str,
    container_ref: &str,
    scratch: &Path,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
) -> Result<Value, String> {
    let out = run_child(ChildCommand {
        file: "docker",
        args: &["inspect".to_owned(), container_ref.to_owned()],
        cwd: scratch,
        env_map: environment,
        input: None,
        timeout_ms: 30_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await?;
    let arr: Vec<Value> =
        serde_json::from_str(&out).map_err(|e| format!("Invalid container inspect JSON: {e}"))?;
    let item = arr
        .into_iter()
        .next()
        .ok_or_else(|| "Missing container inspect result.".to_owned())?;
    if item["Config"]["Labels"][OWNERSHIP_LABEL].as_str() != Some(project) {
        return Err("Refusing an unrelated container.".to_owned());
    }
    Ok(item)
}

pub(super) async fn run_sql(
    project: &str,
    scratch: &Path,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
    source: &str,
    timeout_ms: u64,
    journal: bool,
) -> Result<String, String> {
    let args = vec![
        "exec".to_owned(),
        "-i".to_owned(),
        format!("supabase_db_{project}"),
        "psql".to_owned(),
        "-U".to_owned(),
        "postgres".to_owned(),
        "-d".to_owned(),
        "postgres".to_owned(),
        "-X".to_owned(),
        "-qAt".to_owned(),
        "-v".to_owned(),
        "ON_ERROR_STOP=1".to_owned(),
    ];
    run_child(ChildCommand {
        file: "docker",
        args: &args,
        cwd: scratch,
        env_map: environment,
        input: Some(source),
        timeout_ms,
        include_stderr: false,
        journal,
        secrets,
    })
    .await
}

pub(super) struct CleanupTarget<'a> {
    pub(super) project: &'a str,
    pub(super) network: &'a str,
    pub(super) scratch: &'a Path,
    pub(super) environment: &'a BTreeMap<String, String>,
    pub(super) secrets: &'a [String],
    pub(super) network_created: bool,
    pub(super) has_configuration: bool,
    pub(super) web_image_for_cleanup: &'a str,
}

pub(super) async fn cleanup_owned_resources(target: CleanupTarget<'_>) -> Result<(), String> {
    let CleanupTarget {
        project,
        network,
        scratch,
        environment,
        secrets,
        network_created,
        has_configuration,
        web_image_for_cleanup,
    } = target;
    let mut cleanup_err: Option<String> = None;
    let ids_raw = match run_child(ChildCommand {
        file: "docker",
        args: &[
            "ps".to_owned(),
            "-aq".to_owned(),
            "--filter".to_owned(),
            format!("label={OWNERSHIP_LABEL}={project}"),
        ],
        cwd: scratch,
        env_map: environment,
        input: None,
        timeout_ms: 30_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await
    {
        Ok(out) => out,
        Err(err) => {
            eprintln!("candidate cleanup failed to list containers: {err}");
            cleanup_err = Some(err);
            String::new()
        }
    };
    for id in ids_raw.split_whitespace() {
        if let Err(err) = inspect_owned_container(project, id, scratch, environment, secrets).await
        {
            cleanup_err.get_or_insert(err);
            continue;
        }
        if let Err(err) = run_child(ChildCommand {
            file: "docker",
            args: &["rm".to_owned(), "--force".to_owned(), id.to_owned()],
            cwd: scratch,
            env_map: environment,
            input: None,
            timeout_ms: 30_000,
            include_stderr: false,
            journal: false,
            secrets,
        })
        .await
        {
            cleanup_err.get_or_insert(err);
        }
    }
    if let Ok(vols_raw) = run_child(ChildCommand {
        file: "docker",
        args: &[
            "volume".to_owned(),
            "ls".to_owned(),
            "-q".to_owned(),
            "--filter".to_owned(),
            format!("label={OWNERSHIP_LABEL}={project}"),
        ],
        cwd: scratch,
        env_map: environment,
        input: None,
        timeout_ms: 30_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await
    {
        for vol in vols_raw.split_whitespace() {
            if !vol.starts_with(&format!("{project}_")) {
                cleanup_err.get_or_insert_with(|| "Unowned candidate volume prefix.".to_owned());
                continue;
            }
            if let Ok(meta_out) = run_child(ChildCommand {
                file: "docker",
                args: &["volume".to_owned(), "inspect".to_owned(), vol.to_owned()],
                cwd: scratch,
                env_map: environment,
                input: None,
                timeout_ms: 30_000,
                include_stderr: false,
                journal: false,
                secrets,
            })
            .await
                && let Ok(arr) = serde_json::from_str::<Vec<Value>>(&meta_out)
                && arr
                    .first()
                    .is_some_and(|v| v["Labels"][OWNERSHIP_LABEL].as_str() == Some(project))
            {
                let _ = run_child(ChildCommand {
                    file: "docker",
                    args: &["volume".to_owned(), "rm".to_owned(), vol.to_owned()],
                    cwd: scratch,
                    env_map: environment,
                    input: None,
                    timeout_ms: 30_000,
                    include_stderr: false,
                    journal: false,
                    secrets,
                })
                .await;
            }
        }
    }
    if network_created {
        let _ = run_child(ChildCommand {
            file: "docker",
            args: &["network".to_owned(), "rm".to_owned(), network.to_owned()],
            cwd: scratch,
            env_map: environment,
            input: None,
            timeout_ms: 30_000,
            include_stderr: false,
            journal: false,
            secrets,
        })
        .await;
    }
    if has_configuration
        && !web_image_for_cleanup.is_empty()
        && scratch.join("runtime-data").exists()
    {
        let _ = run_child(ChildCommand {
            file: "docker",
            args: &[
                "run".to_owned(),
                "--rm".to_owned(),
                "--network".to_owned(),
                "none".to_owned(),
                "--user".to_owned(),
                "0".to_owned(),
                "--label".to_owned(),
                format!("{OWNERSHIP_LABEL}={project}"),
                "--mount".to_owned(),
                format!("type=bind,src={},dst=/candidate", scratch.display()),
                "--entrypoint".to_owned(),
                "/bin/sh".to_owned(),
                web_image_for_cleanup.to_owned(),
                "-c".to_owned(),
                "rm -rf /candidate/runtime-data".to_owned(),
            ],
            cwd: scratch,
            env_map: environment,
            input: None,
            timeout_ms: 60_000,
            include_stderr: false,
            journal: false,
            secrets,
        })
        .await;
    }
    if let Some(err) = cleanup_err {
        return Err(err);
    }
    println!("Candidate owned containers, volumes, network and fictional scratch data cleaned.");
    Ok(())
}
