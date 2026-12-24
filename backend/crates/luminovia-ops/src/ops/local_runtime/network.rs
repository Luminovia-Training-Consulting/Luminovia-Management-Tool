//! Ownership-checked Docker network management for the local Supabase runtime.
//!
//! Ported from `scripts/runtime-network.mjs`, reusing pure definition/binding
//! validators from `local_ops.rs`.

use super::super::local_ops;
use super::command::{CommandOptions, run_command};
use super::helpers::clean_environment;
use super::{RuntimeError, RuntimeErrorKind};
use serde_json::Value;
use std::future::Future;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;
use std::time::Duration;
use tokio::net::TcpListener;

const OWNER_LABEL: &str = "org.luminovia.portal";
const PURPOSE_LABEL: &str = "org.luminovia.portal.network";
const BINDING_OPTION: &str = "com.docker.network.bridge.host_binding_ipv4";
const OTHER_CHECKOUT_HELP: &str = "If another Luminovia checkout is running, run ./portal stop in that checkout, then retry here. Use ./portal github for a separate preview.";

fn docker_env(docker_host: Option<&str>) -> Vec<(String, String)> {
    let mut env = clean_environment(&[]);
    env.retain(|(k, _)| k != "DOCKER_CONTEXT");
    if let Some(host) = docker_host {
        env.retain(|(k, _)| k != "DOCKER_HOST");
        env.push(("DOCKER_HOST".to_owned(), host.to_owned()));
    }
    env
}

async fn run_docker(
    checkout: &Path,
    docker_host: Option<&str>,
    args: &[&str],
    timeout: Duration,
) -> Result<String, RuntimeError> {
    let mut opts = CommandOptions::new(checkout, docker_env(docker_host));
    opts.quiet = true;
    opts.timeout = timeout;
    run_command(Path::new("docker"), args, opts).await
}

/// Checks that the configured local portal port on `127.0.0.1` is free without altering listeners.
pub async fn assert_local_portal_port_available(site: &str) -> Result<(), RuntimeError> {
    let url = local_ops::local_url(site, "Portal URL")
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::InvalidInput, e))?;
    let port = url.port_or_known_default().unwrap_or(80);
    let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    match TcpListener::bind(addr).await {
        Ok(listener) => {
            drop(listener);
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => Err(RuntimeError::bind_failed(
            format!("Local portal port {port} is already in use. {OTHER_CHECKOUT_HELP}"),
        )),
        Err(err) => Err(RuntimeError::bind_failed(format!(
            "Cannot bind local portal port {port} ({err})."
        ))),
    }
}

/// Detects a running local project even when another checkout uses a different frontend port.
pub async fn assert_no_running_project(
    checkout: &Path,
    docker_host: Option<&str>,
    project: &str,
) -> Result<(), RuntimeError> {
    local_ops::network_name(project)
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::InvalidInput, e))?;
    let edge = format!("supabase_edge_runtime_{project}");
    let db = format!("supabase_db_{project}");
    let kong = format!("supabase_kong_{project}");
    let filter = format!("name=^/supabase_(edge_runtime|db|kong)_{project}$");
    let running = run_docker(
        checkout,
        docker_host,
        &["ps", "--filter", &filter, "--format", "{{.Names}}"],
        Duration::from_secs(10),
    )
    .await?;
    if running.trim().lines().any(|line| {
        let name = line.trim();
        name == edge || name == db || name == kong
    }) {
        return Err(RuntimeError::project_running(format!(
            "Local project {project} is already running. {OTHER_CHECKOUT_HELP}"
        )));
    }
    Ok(())
}

async fn inspect_network_with<F, Fut>(
    project: &str,
    docker: &mut F,
) -> Result<Option<Value>, RuntimeError>
where
    F: FnMut(Vec<String>) -> Fut,
    Fut: Future<Output = Result<String, RuntimeError>>,
{
    let net = local_ops::network_name(project)
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::InvalidInput, e))?;
    let names = docker(vec![
        "network".to_owned(),
        "ls".to_owned(),
        "--format".to_owned(),
        "{{.Name}}".to_owned(),
    ])
    .await?;
    if !names.lines().any(|line| line.trim() == net) {
        return Ok(None);
    }
    let raw = docker(vec!["network".to_owned(), "inspect".to_owned(), net]).await?;
    let arr: Vec<Value> = serde_json::from_str(&raw).map_err(|e| {
        RuntimeError::new(
            RuntimeErrorKind::Network,
            format!("invalid docker network JSON: {e}"),
        )
    })?;
    Ok(arr.into_iter().next())
}

/// Creates the owned loopback network if missing and verifies its definition.
pub async fn ensure_loopback_network(
    checkout: &Path,
    docker_host: Option<&str>,
    project: &str,
) -> Result<String, RuntimeError> {
    let mut runner = |args: Vec<String>| {
        let checkout = checkout.to_path_buf();
        let host = docker_host.map(str::to_owned);
        async move {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            run_docker(&checkout, host.as_deref(), &refs, Duration::from_secs(300)).await
        }
    };
    let mut network = inspect_network_with(project, &mut runner).await?;
    if network.is_none() {
        let net = local_ops::network_name(project)
            .map_err(|e| RuntimeError::new(RuntimeErrorKind::InvalidInput, e))?;
        let owner_val = format!("{OWNER_LABEL}={project}");
        let purpose_val = format!("{PURPOSE_LABEL}=loopback-v1");
        let bind_val = format!("{BINDING_OPTION}=127.0.0.1");
        runner(vec![
            "network".to_owned(),
            "create".to_owned(),
            "--driver".to_owned(),
            "bridge".to_owned(),
            "--label".to_owned(),
            owner_val,
            "--label".to_owned(),
            purpose_val,
            "--opt".to_owned(),
            bind_val,
            net,
        ])
        .await?;
        network = inspect_network_with(project, &mut runner).await?;
    }
    let net_val = network.ok_or_else(|| {
        RuntimeError::new(
            RuntimeErrorKind::Network,
            "Refusing to change an unowned Docker network.",
        )
    })?;
    local_ops::assert_network_definition(&net_val, project)
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Network, e))?;
    net_val
        .get("Name")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| RuntimeError::new(RuntimeErrorKind::Network, "Missing Docker network name."))
}

/// Removes an entirely unused owned loopback network; never detaches containers.
pub async fn remove_loopback_network(
    checkout: &Path,
    docker_host: Option<&str>,
    project: &str,
) -> Result<(), RuntimeError> {
    let mut runner = |args: Vec<String>| {
        let checkout = checkout.to_path_buf();
        let host = docker_host.map(str::to_owned);
        async move {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            run_docker(&checkout, host.as_deref(), &refs, Duration::from_secs(300)).await
        }
    };
    let Some(network) = inspect_network_with(project, &mut runner).await? else {
        return Ok(());
    };
    local_ops::assert_network_definition(&network, project)
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Network, e))?;
    if network
        .get("Containers")
        .and_then(Value::as_object)
        .is_some_and(|c| !c.is_empty())
    {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Network,
            "The owned Docker network is still in use; no containers were detached.",
        ));
    }
    let name = network.get("Name").and_then(Value::as_str).ok_or_else(|| {
        RuntimeError::new(RuntimeErrorKind::Network, "Missing Docker network name.")
    })?;
    runner(vec!["network".to_owned(), "rm".to_owned(), name.to_owned()]).await?;
    Ok(())
}

async fn project_containers_with<F, Fut>(
    project: &str,
    docker: &mut F,
) -> Result<Vec<Value>, RuntimeError>
where
    F: FnMut(Vec<String>) -> Fut,
    Fut: Future<Output = Result<String, RuntimeError>>,
{
    let filter = format!("label=com.supabase.cli.project={project}");
    let out = docker(vec![
        "ps".to_owned(),
        "--all".to_owned(),
        "--filter".to_owned(),
        filter,
        "--format".to_owned(),
        "{{.ID}}".to_owned(),
    ])
    .await?;
    let ids: Vec<String> = out
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let format = r#"{"Name":{{json .Name}},"Labels":{{json .Config.Labels}},"Networks":{{json .NetworkSettings.Networks}},"Ports":{{json .NetworkSettings.Ports}},"Running":{{json .State.Running}}}"#;
    let mut args = vec![
        "inspect".to_owned(),
        "--type".to_owned(),
        "container".to_owned(),
        "--format".to_owned(),
        format.to_owned(),
        "--".to_owned(),
    ];
    args.extend(ids.iter().cloned());
    let inspected = docker(args).await?;
    let lines: Vec<&str> = inspected
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if lines.len() != ids.len() {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Network,
            "Incomplete Docker container inspection.",
        ));
    }
    lines
        .into_iter()
        .map(|l| {
            serde_json::from_str(l).map_err(|e| {
                RuntimeError::new(
                    RuntimeErrorKind::Network,
                    format!("invalid container JSON: {e}"),
                )
            })
        })
        .collect()
}

/// Detects existing project containers with non-loopback or wrong-network bindings.
pub async fn stack_needs_network_migration(
    checkout: &Path,
    docker_host: Option<&str>,
    project: &str,
) -> Result<bool, RuntimeError> {
    let mut runner = |args: Vec<String>| {
        let checkout = checkout.to_path_buf();
        let host = docker_host.map(str::to_owned);
        async move {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            run_docker(&checkout, host.as_deref(), &refs, Duration::from_secs(300)).await
        }
    };
    let containers = project_containers_with(project, &mut runner).await?;
    Ok(containers
        .iter()
        .any(|c| local_ops::assert_container_bindings(c, project).is_err()))
}

/// Verifies owned Docker network and all running service containers via an injectable Docker runner.
pub async fn verify_loopback_bindings_with<F, Fut>(
    project: &str,
    edge: bool,
    mut docker: F,
) -> Result<(), RuntimeError>
where
    F: FnMut(Vec<String>) -> Fut,
    Fut: Future<Output = Result<String, RuntimeError>>,
{
    let network = inspect_network_with(project, &mut docker)
        .await?
        .ok_or_else(|| {
            RuntimeError::new(
                RuntimeErrorKind::Network,
                "The owned Docker network is missing.",
            )
        })?;
    local_ops::assert_network_definition(&network, project)
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Network, e))?;
    let containers = project_containers_with(project, &mut docker).await?;
    for c in &containers {
        if c.get("Running").and_then(Value::as_bool) == Some(true) {
            local_ops::assert_container_bindings(c, project)
                .map_err(|e| RuntimeError::new(RuntimeErrorKind::Network, e))?;
        }
    }
    let mut required = vec!["db", "kong"];
    if edge {
        required.push("edge_runtime");
    }
    for service in required {
        let expected_name = format!("/supabase_{service}_{project}");
        let running = containers.iter().any(|c| {
            c.get("Running").and_then(Value::as_bool) == Some(true)
                && c.get("Name").and_then(Value::as_str) == Some(expected_name.as_str())
        });
        if !running {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Network,
                format!("Expected local service {service} is not running."),
            ));
        }
    }
    Ok(())
}

/// Async verification of owned loopback Docker network and required services.
pub async fn verify_loopback_bindings(
    checkout: &Path,
    docker_host: Option<&str>,
    project: &str,
    edge: bool,
) -> Result<(), RuntimeError> {
    verify_loopback_bindings_with(project, edge, |args| {
        let checkout = checkout.to_path_buf();
        let host = docker_host.map(str::to_owned);
        async move {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            run_docker(&checkout, host.as_deref(), &refs, Duration::from_secs(300)).await
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn docker_networking_rejects_public_host_bindings_extra_networks_and_unowned_resources() {
        let project = "luminovia-portal-test-1234abcd";
        let name = local_ops::network_name(project).unwrap();
        let network = json!({
            "Name": name,
            "Labels": {
                "org.luminovia.portal": project,
                "org.luminovia.portal.network": "loopback-v1",
            },
            "Driver": "bridge",
            "Options": { "com.docker.network.bridge.host_binding_ipv4": "127.0.0.1" },
            "EnableIPv6": false,
        });
        local_ops::assert_network_definition(&network, project).unwrap();

        let mut bad_labels = network.clone();
        bad_labels["Labels"] = json!({});
        assert!(
            local_ops::assert_network_definition(&bad_labels, project)
                .unwrap_err()
                .contains("unowned")
        );

        let mut bad_opts = network;
        bad_opts["Options"] = json!({});
        assert!(
            local_ops::assert_network_definition(&bad_opts, project)
                .unwrap_err()
                .contains("loopback")
        );

        let container = json!({
            "Name": format!("/supabase_kong_{project}"),
            "Labels": { "com.supabase.cli.project": project },
            "Networks": { name.clone(): {} },
            "Ports": { "8000/tcp": [{ "HostIp": "127.0.0.1", "HostPort": "55321" }] },
        });
        local_ops::assert_container_bindings(&container, project).unwrap();

        for ip in ["", "0.0.0.0", "::", "192.168.1.2"] {
            let mut bad_port = container.clone();
            bad_port["Ports"] = json!({ "8000/tcp": [{ "HostIp": ip, "HostPort": "55321" }] });
            assert!(
                local_ops::assert_container_bindings(&bad_port, project)
                    .unwrap_err()
                    .contains("outside loopback")
            );
        }

        let mut extra_net = container;
        extra_net["Networks"] = json!({ name: {}, "bridge": {} });
        assert!(
            local_ops::assert_container_bindings(&extra_net, project)
                .unwrap_err()
                .contains("outside its owned")
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn readiness_confirms_projected_containers_in_one_inspection_without_env() {
        let project = "luminovia-portal-test-1234abcd";
        let network = local_ops::network_name(project).unwrap();
        let services = ["db", "kong", "edge_runtime", "storage"];
        let refs: Vec<String> = services
            .iter()
            .map(|s| format!("supabase_{s}_{project}"))
            .collect();
        let trace: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
        let incomplete = Rc::new(RefCell::new(false));

        let run_mock = |trace: Rc<RefCell<Vec<Vec<String>>>>,
                        incomplete: Rc<RefCell<bool>>,
                        refs: Vec<String>,
                        network: String| {
            move |args: Vec<String>| {
                let trace = trace.clone();
                let incomplete = incomplete.clone();
                let refs = refs.clone();
                let network = network.clone();
                async move {
                    trace.borrow_mut().push(args.clone());
                    if args[0] == "network" && args[1] == "ls" {
                        return Ok(format!("{network}\n"));
                    }
                    if args[0] == "network" && args[1] == "inspect" {
                        return Ok(json!([{
                            "Name": network,
                            "Labels": {
                                "org.luminovia.portal": project,
                                "org.luminovia.portal.network": "loopback-v1"
                            },
                            "Driver": "bridge",
                            "Options": { "com.docker.network.bridge.host_binding_ipv4": "127.0.0.1" },
                            "EnableIPv6": false
                        }])
                        .to_string());
                    }
                    if args[0] == "ps" {
                        return Ok(refs.join("\n"));
                    }
                    if args[0] == "inspect" {
                        let sep = args.iter().position(|a| a == "--").unwrap();
                        let mut targets = args[sep + 1..].to_vec();
                        if *incomplete.borrow() {
                            targets.pop();
                        }
                        let lines: Vec<String> = targets
                            .into_iter()
                            .map(|name| {
                                json!({
                                    "Name": format!("/{name}"),
                                    "Labels": { "com.supabase.cli.project": project },
                                    "Networks": { network.clone(): {} },
                                    "Ports": {},
                                    "Running": true
                                })
                                .to_string()
                            })
                            .collect();
                        return Ok(lines.join("\n"));
                    }
                    Err(RuntimeError::new(RuntimeErrorKind::Docker, "unexpected"))
                }
            }
        };

        verify_loopback_bindings_with(
            project,
            true,
            run_mock(
                trace.clone(),
                incomplete.clone(),
                refs.clone(),
                network.clone(),
            ),
        )
        .await
        .unwrap();

        let inspections: Vec<Vec<String>> = trace
            .borrow()
            .iter()
            .filter(|a| a[0] == "inspect")
            .cloned()
            .collect();
        assert_eq!(inspections.len(), 1);
        let sep = inspections[0].iter().position(|a| a == "--").unwrap();
        assert_eq!(inspections[0][sep + 1..], refs);
        let fmt_idx = inspections[0].iter().position(|a| a == "--format").unwrap();
        let proj = &inspections[0][fmt_idx + 1];
        assert!(proj.contains("NetworkSettings"));
        assert!(!proj.contains("Config.Env"));

        *incomplete.borrow_mut() = true;
        let err = verify_loopback_bindings_with(
            project,
            true,
            run_mock(trace, incomplete, refs, network),
        )
        .await
        .unwrap_err();
        assert!(
            err.message
                .contains("Incomplete Docker container inspection")
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn occupied_local_portal_port_returns_bind_failed_error() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let err = assert_local_portal_port_available(&format!("http://127.0.0.1:{port}"))
            .await
            .unwrap_err();
        assert_eq!(err.kind, RuntimeErrorKind::PortalBindFailed);
        assert!(err.is_actionable_startup_error());
        assert!(
            err.message
                .contains(&format!("Local portal port {port} is already in use"))
        );
        drop(listener);
        assert_local_portal_port_available(&format!("http://127.0.0.1:{port}"))
            .await
            .unwrap();
    }
}
