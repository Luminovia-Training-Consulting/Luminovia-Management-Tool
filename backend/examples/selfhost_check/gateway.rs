use super::{
    Env, docker,
    routes::{CASES, verify},
};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

const LABEL: &str = "org.luminovia.gateway-check";
const ROUTE_MARKER: &str = "# route: ";
const PROBE: &str = r#"if [ -n "$3" ]; then { printf '%s %s HTTP/1.1\r\nHost: portal-check\r\napikey: %s\r\nConnection: close\r\n\r\n' "$1" "$2" "$3"; if [ "$4" = "wait" ]; then sleep 0.5; fi; } | nc -w 3 127.0.0.1 8000; else { printf '%s %s HTTP/1.1\r\nHost: portal-check\r\nConnection: close\r\n\r\n' "$1" "$2"; if [ "$4" = "wait" ]; then sleep 0.5; fi; } | nc -w 3 127.0.0.1 8000; fi"#;

fn substitute(template: &str, server: &Env) -> Result<String, &'static str> {
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("{$") {
        rendered.push_str(before);
        if let Some((expr, tail)) = after.split_once('}') {
            let name = expr.strip_suffix(':').unwrap_or(expr);
            if !name.is_empty() && name.bytes().all(|c| c.is_ascii_uppercase() || c == b'_') {
                rendered.push_str(
                    server
                        .get(name)
                        .ok_or("Unexpected gateway configuration placeholder.")?,
                );
                rest = tail;
            } else {
                rendered.push_str("{$");
                rest = after;
            }
        } else {
            rendered.push_str("{$");
            rest = after;
        }
    }
    rendered.push_str(rest);
    Ok(rendered)
}

fn route_marker(line: &str) -> Option<(&str, &str)> {
    let indent = line.len() - line.trim_start_matches(['\t', ' ']).len();
    let name = line[indent..].strip_prefix(ROUTE_MARKER)?.trim();
    (!name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
    .then_some((&line[..indent], name))
}

pub(super) fn render(template: &str, server: &Env) -> Result<String, &'static str> {
    let template = substitute(template, server)?;
    let mut result = String::with_capacity(template.len() + 1024);
    let mut injected = 0usize;
    for line in template.split_inclusive('\n') {
        result.push_str(line);
        let bare = line.strip_suffix('\n').unwrap_or(line);
        if let Some((indent, name)) = route_marker(bare) {
            result.push_str(indent);
            result.push_str("header x-portal-test-route ");
            result.push_str(name);
            result.push('\n');
            injected += 1;
        }
    }
    if injected == 0 {
        return Err("Expected at least one gateway route marker.");
    }
    Ok(result)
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
    let template = fs::read_to_string(here.join("caddy/Caddyfile"))
        .map_err(|_| "Could not read the gateway configuration template.")?;
    write_private(&directory.join("Caddyfile"), &render(&template, server)?)
}

fn readiness(name: &str) -> Result<(), &'static str> {
    for attempt in 0..60 {
        if docker(&["exec", name, "nc", "-z", "127.0.0.1", "8000"], 10).is_ok() {
            return Ok(());
        }
        if attempt != 59 {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    Err("Owned isolated Caddy did not become ready.")
}

fn probe(
    name: &str,
    method: &str,
    path: &str,
    apikey: &str,
    wait: bool,
) -> Result<String, &'static str> {
    docker(
        &[
            "exec",
            name,
            "sh",
            "-c",
            PROBE,
            "gateway-probe",
            method,
            path,
            apikey,
            if wait { "wait" } else { "" },
        ],
        120,
    )
}

fn exercise(name: &str, server: &Env) -> Result<(), &'static str> {
    docker(&["start", name], 120)?;
    readiness(name)?;
    for &(path, status, route, method) in CASES {
        let response = probe(name, method, path, "", false)?;
        verify(&response, status, route)?;
    }
    let anon_key = server
        .get("ANON_KEY")
        .map(String::as_str)
        .ok_or("Missing ANON_KEY for boundary probe.")?;
    let service_role_key = server
        .get("SERVICE_ROLE_KEY")
        .map(String::as_str)
        .ok_or("Missing SERVICE_ROLE_KEY for boundary probe.")?;
    for (method, path, apikey, wait, expected) in [
        ("GET", "/auth/v1/admin/users", "", false, 401),
        ("GET", "/auth/v1/admin/users", service_role_key, true, 502),
        ("GET", "/rest/v1/profiles", "", false, 401),
        ("GET", "/rest/v1/", anon_key, false, 403),
        ("GET", "/realtime/v1/websocket", "", false, 401),
        ("GET", "/realtime/v1/websocket?apikey=", "", false, 401),
        ("GET", "/auth/v1/.well-known/jwks.json", "", true, 502),
        ("GET", "/storage/v1/status", "", true, 502),
    ] {
        let response = probe(name, method, path, apikey, wait)?;
        verify(&response, expected, None)?;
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
    let mount = format!("type=bind,src={path},dst=/etc/caddy,readonly");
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
            "64m",
            "--pids-limit",
            "64",
            "--security-opt",
            "no-new-privileges:true",
            "--mount",
            &mount,
            "--entrypoint",
            "caddy",
            image,
            "run",
            "--config",
            "/etc/caddy/Caddyfile",
            "--adapter",
            "caddyfile",
        ],
        120,
    )?;
    let tested = exercise(name, server);
    cleanup(name)?;
    tested?;
    println!(
        "PASS: {} actual isolated Caddy function routes + 8 boundary assertions; accounts subpaths accepted, lookalikes/internal/unknown workers denied.",
        CASES.len()
    );
    Ok(())
}

#[test]
fn routing_caddyfile_substitutes_config_and_marks_route_handlers() {
    let server = Env::from([("ANON_KEY".to_owned(), "synthetic".to_owned())]);
    let output = render(
        "\t\thandle /functions/v1/files {\n\t\t\t# route: portal-function-files\n\t\t\trespond 503\n\t\t}\n\t\t# {$ANON_KEY:}\n",
        &server,
    )
    .unwrap();
    assert!(output.contains("\t\t\t# route: portal-function-files\n"));
    assert!(output.contains("\t\t\theader x-portal-test-route portal-function-files\n"));
    assert!(output.contains("\t\t# synthetic\n"));
    assert!(render("\t\thandle /x { respond 503 }\n", &server).is_err());
    assert!(render("# route: ok\n{$MISSING:}\n", &server).is_err());
}

#[test]
fn actual_caddyfile_marks_every_function_route_and_preserves_template() {
    let source = include_str!("../../../deploy/hostinger/selfhost/caddy/Caddyfile");
    let server = source
        .split("{$")
        .skip(1)
        .filter_map(|s| s.split_once('}'))
        .map(|(expr, _)| {
            (
                expr.strip_suffix(':').unwrap_or(expr).to_owned(),
                "fictional".to_owned(),
            )
        })
        .collect();
    let rendered = render(source, &server).unwrap();
    let expected_markers = source.matches(ROUTE_MARKER).count();
    assert!(expected_markers >= 22);
    assert_eq!(
        rendered.matches("header x-portal-test-route ").count(),
        expected_markers
    );
    let stripped = rendered
        .lines()
        .filter(|line| !line.trim_start().starts_with("header x-portal-test-route "))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert_eq!(stripped, substitute(source, &server).unwrap());
}
