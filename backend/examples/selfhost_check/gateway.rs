use super::{
    Env, docker,
    routes::{CASES, verify},
};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

const LABEL: &str = "org.luminovia.gateway-check";
const BOOTSTRAP: &str = "dynamic_resources:\n  cds_config:\n    path_config_source: {path: /etc/envoy/cds.yaml}\n    resource_api_version: V3\n  lds_config:\n    path_config_source: {path: /etc/envoy/lds.yaml}\n    resource_api_version: V3\nnode: {cluster: portal-check, id: portal-check}\n";
const PROBE: &str = r#"exec 3<>/dev/tcp/127.0.0.1/8000; printf '%s %s HTTP/1.1\r\nHost: portal-check\r\nConnection: close\r\n\r\n' "$1" "$2" >&3; cat <&3"#;

fn substitute(template: &str, server: &Env) -> Result<String, &'static str> {
    let mut rendered = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("${") {
        rendered.push_str(before);
        if let Some((name, tail)) = after.split_once('}')
            && !name.is_empty()
            && name.bytes().all(|c| c.is_ascii_uppercase() || c == b'_')
        {
            rendered.push_str(
                server
                    .get(name)
                    .ok_or("Unexpected gateway configuration placeholder.")?,
            );
            rest = tail;
        } else {
            rendered.push_str("${");
            rest = after;
        }
    }
    rendered.push_str(rest);
    Ok(rendered)
}

fn route_indent(line: &str) -> Option<&str> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    (indent > 0 && &line[indent..] == "routes:").then(|| &line[..indent])
}

pub(super) fn render(template: &str, server: &Env) -> Result<String, &'static str> {
    if template
        .split('\n')
        .filter(|line| route_indent(line).is_some())
        .count()
        != 1
    {
        return Err("Expected one gateway virtual host routes block.");
    }
    let template = substitute(template, server)?;
    let mut result = String::new();
    for line in template.split_inclusive('\n') {
        if let Some(indent) = route_indent(line.strip_suffix('\n').unwrap_or(line)) {
            for header in [
                "response_headers_to_add:",
                "  - header:",
                "      key: x-portal-test-route",
                "      value: '%ROUTE_NAME%'",
            ] {
                result.push_str(indent);
                result.push_str(header);
                result.push('\n');
            }
        }
        result.push_str(line);
    }
    Ok(result)
}

fn isolated_clusters(source: &str) -> String {
    let mut result = String::new();
    for line in source.split_inclusive('\n') {
        let replacement = line.split_once("address: ").and_then(|(prefix, address)| {
            [
                "auth\n",
                "rest\n",
                "realtime-dev.supabase-realtime\n",
                "storage\n",
                "functions\n",
            ]
            .contains(&address)
            .then_some(prefix)
        });
        if let Some(prefix) = replacement {
            result.push_str(prefix);
            result.push_str("address: 127.0.0.1\n");
        } else {
            result.push_str(line);
        }
    }
    result
}

fn write_private(path: &Path, contents: &str) -> Result<(), &'static str> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .and_then(|mut file| file.write_all(contents.as_bytes()))
        .map_err(|_| "Could not write private gateway configuration.")
}

fn prepare(here: &Path, directory: &Path, server: &Env) -> Result<(), &'static str> {
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = DirBuilder::new();
    builder
        .create(directory)
        .map_err(|_| "Could not create private gateway configuration directory.")?;
    let read = |file| {
        fs::read_to_string(here.join(file))
            .map_err(|_| "Could not read the gateway configuration template.")
    };
    write_private(
        &directory.join("lds.yaml"),
        &render(&read("envoy/lds.template.yaml")?, server)?,
    )?;
    write_private(
        &directory.join("cds.yaml"),
        &isolated_clusters(&read("envoy/cds.yaml")?),
    )?;
    write_private(&directory.join("envoy.yaml"), BOOTSTRAP)
}

fn readiness(name: &str) -> Result<(), &'static str> {
    for attempt in 0..60 {
        if docker(
            &["exec", name, "bash", "-c", "true </dev/tcp/127.0.0.1/8000"],
            10,
        )
        .is_ok()
        {
            return Ok(());
        }
        if attempt != 59 {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    Err("Owned isolated Envoy did not become ready.")
}

fn exercise(name: &str) -> Result<(), &'static str> {
    docker(&["start", name], 120)?;
    readiness(name)?;
    for &(path, status, route, method) in CASES {
        let response = docker(
            &[
                "exec",
                name,
                "bash",
                "-c",
                PROBE,
                "gateway-probe",
                method,
                path,
            ],
            120,
        )?;
        verify(&response, status, route)?;
    }
    Ok(())
}

fn cleanup(name: &str) -> Result<(), &'static str> {
    let labels = docker(
        &["inspect", "--format", "{{json .Config.Labels}}", name],
        120,
    )?;
    let labels: serde_json::Value =
        serde_json::from_str(&labels).map_err(|_| "Refusing unrelated gateway cleanup.")?;
    if labels.get(LABEL).and_then(serde_json::Value::as_str) != Some(name) {
        return Err("Refusing unrelated gateway cleanup.");
    }
    docker(&["rm", "--force", name], 120)?;
    Ok(())
}

pub(super) fn check(
    here: &Path,
    directory: &Path,
    server: &Env,
    image: &str,
) -> Result<(), &'static str> {
    let temporary = tempfile::Builder::new()
        .prefix("portal-gateway-check-")
        .tempdir_in(directory)
        .map_err(|_| "Could not create a private gateway test directory.")?;
    let name = temporary
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Invalid gateway test name.")?;
    let configuration = temporary.path().join("gateway");
    prepare(here, &configuration, server)?;
    let path = configuration
        .to_str()
        .ok_or("Invalid gateway test mount path.")?;
    let mount = format!("type=bind,src={path},dst=/etc/envoy,readonly");
    let label = format!("{LABEL}={name}");
    docker(
        &[
            "create",
            "--name",
            name,
            "--label",
            &label,
            "--network",
            "none",
            "--log-driver",
            "none",
            "--memory",
            "256m",
            "--pids-limit",
            "64",
            "--security-opt",
            "no-new-privileges:true",
            "--mount",
            &mount,
            "--entrypoint",
            "envoy",
            image,
            "-c",
            "/etc/envoy/envoy.yaml",
            "--concurrency",
            "1",
            "--log-level",
            "critical",
        ],
        120,
    )?;
    let tested = exercise(name);
    cleanup(name)?;
    tested?;
    println!(
        "PASS: {} actual isolated Envoy function routes; accounts subpaths accepted, lookalikes/internal/unknown workers denied.",
        CASES.len()
    );
    Ok(())
}

#[test]
fn routing_listener_substitutes_config_and_marks_one_routes_block() {
    let server = Env::from([("ANON_KEY".to_owned(), "synthetic".to_owned())]);
    let output = render("  routes:\n    secret: ${ANON_KEY}\n", &server).unwrap();
    assert!(output.contains("  response_headers_to_add:\n"));
    assert!(output.contains("    secret: synthetic"));
    assert!(render("  routes:\n  routes:\n", &server).is_err());
    assert!(render("  routes:\n    key: ${MISSING}\n", &server).is_err());
    assert_eq!(
        isolated_clusters("  address: rest\n  address: others\n"),
        "  address: 127.0.0.1\n  address: others\n"
    );
}

#[test]
fn actual_listener_marks_the_virtual_host_and_preserves_its_routes() {
    let source = include_str!("../../../deploy/hostinger/selfhost/envoy/lds.template.yaml");
    let server = source
        .split("${")
        .skip(1)
        .filter_map(|s| s.split_once('}'))
        .map(|(key, _)| (key.to_owned(), "fictional".to_owned()))
        .collect();
    let rendered = render(source, &server).unwrap();
    let host = rendered
        .split_once("virtual_hosts:\n                  - name: supabase_host\n")
        .unwrap()
        .1
        .split_once("http_filters:")
        .unwrap()
        .0;
    let field = "                    ";
    let header = [
        "response_headers_to_add:",
        "  - header:",
        "      key: x-portal-test-route",
        "      value: '%ROUTE_NAME%'",
    ]
    .map(|line| format!("{field}{line}\n"))
    .concat();
    assert_eq!(host.matches("response_headers_to_add:").count(), 1);
    let (before, after) = host.split_once(&header).unwrap();
    assert!(before.contains(&format!(
        "\n{field}request_headers_to_add:\n{field}  - header:"
    )));
    assert!(after.starts_with(&format!("{field}routes:\n{field}  - match:")));
    assert_eq!(
        rendered.replacen(&header, "", 1),
        substitute(source, &server).unwrap()
    );
}
