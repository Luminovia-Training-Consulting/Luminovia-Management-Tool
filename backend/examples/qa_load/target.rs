use std::{
    collections::BTreeMap, env, fs::OpenOptions, io::Read, path::Path, process::Stdio,
    time::Duration,
};

use reqwest::Url;
use serde_json::Value;
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

const INVALID: &str = "QA load target is not an owned disposable stack";
const CREDENTIALS: &str = "QA credentials are invalid";
pub(super) const ORIGIN: &str = "http://127.0.0.1:5273";
const LIMIT: usize = 1024 * 1024;

pub(super) struct Target {
    pub(super) base: Url,
    pub(super) anon: String,
    pub(super) service: String,
    pub(super) password: String,
    pub(super) sessions: usize,
}

fn read(path: &Path) -> Result<String, &'static str> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|_| INVALID)?;
    if !file.metadata().map_err(|_| INVALID)?.is_file() {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    file.take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() > LIMIT {
        return Err(INVALID);
    }
    String::from_utf8(bytes).map_err(|_| INVALID)
}

fn config(text: &str, section: &str, key: &str) -> Option<String> {
    let mut current = "";
    let mut found = None;
    for line in text.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            current = header.split_once(']')?.0;
        } else if current == section
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            if found.is_some() {
                return None;
            }
            let value = value.trim();
            let value = if let Some(quoted) = value.strip_prefix('"') {
                let (text, rest) = quoted.split_once('"')?;
                if !rest.trim().is_empty() && !rest.trim_start().starts_with('#') {
                    return None;
                }
                text
            } else {
                value.split('#').next()?.trim()
            };
            found = Some(value.to_owned());
        }
    }
    found
}

fn eligible(
    id: &str,
    port: u16,
    origin: &str,
    mode: &str,
    container: &str,
    sessions: usize,
) -> bool {
    mode == "1"
        && id
            .strip_prefix("luminovia-portal-test-")
            .is_some_and(|suffix| {
                suffix.len() == 8
                    && suffix
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
        && container == format!("supabase_db_{id}")
        && origin == ORIGIN
        && port >= 1024
        && ![54321, 56321].contains(&port)
        && [15, 25].contains(&sessions)
}

async fn docker(args: &[&str]) -> Result<String, &'static str> {
    timeout(Duration::from_secs(10), async {
        let mut process = Command::new("docker")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| INVALID)?;
        let mut output = Vec::new();
        process
            .stdout
            .take()
            .ok_or(INVALID)?
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut output)
            .await
            .map_err(|_| INVALID)?;
        if output.len() > LIMIT || !process.wait().await.map_err(|_| INVALID)?.success() {
            return Err(INVALID);
        }
        String::from_utf8(output).map_err(|_| INVALID)
    })
    .await
    .map_err(|_| INVALID)?
}

fn local_docker_host(host: &str) -> bool {
    if host.starts_with("unix:///") || host.starts_with("npipe:////./pipe/") {
        return true;
    }
    Url::parse(host).is_ok_and(|url| {
        matches!(url.scheme(), "tcp" | "http" | "https")
            && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
            && url.username().is_empty()
            && url.password().is_none()
    })
}

async fn verify_docker_endpoint() -> Result<(), &'static str> {
    let context = env::var("DOCKER_CONTEXT").unwrap_or_default();
    let host = env::var("DOCKER_HOST").unwrap_or_default();
    let endpoint = if context.is_empty() && !host.is_empty() {
        host
    } else {
        let mut args = vec![
            "context",
            "inspect",
            "--format",
            "{{.Endpoints.docker.Host}}",
        ];
        if !context.is_empty() {
            args.extend(["--", context.as_str()]);
        }
        docker(&args).await?
    };
    if !local_docker_host(endpoint.trim()) {
        return Err(INVALID);
    }
    Ok(())
}

fn parse_upstream_port(text: &str) -> Option<u16> {
    let port = text.trim().parse::<u16>().ok()?;
    (port >= 1024).then_some(port)
}

async fn verify_local_gateway(port: u16) -> Result<(), &'static str> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|_| INVALID)?;
    let url = format!("http://127.0.0.1:{port}/health/live");
    let response = client.get(url).send().await.map_err(|_| INVALID)?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(INVALID);
    }
    let body = response.text().await.map_err(|_| INVALID)?;
    if body != "ok\n" {
        return Err(INVALID);
    }
    Ok(())
}

async fn verify(root: &Path, id: &str, port: u16, mail: Option<u16>) -> Result<(), &'static str> {
    let network = format!("portal_network_{id}");
    let names = docker(&["network", "ls", "--format", "{{.Name}}"]).await?;
    if !names.lines().any(|name| name == network) {
        return Err(INVALID);
    }
    let metadata = docker(&[
        "network", "inspect", "--format",
        r#"{"Name":{{json .Name}},"Labels":{{json .Labels}},"Driver":{{json .Driver}},"Options":{{json .Options}},"EnableIPv6":{{json .EnableIPv6}}}"#,
        &network,
    ]).await?;
    let fields: Value = serde_json::from_str(&metadata).map_err(|_| INVALID)?;
    if fields["Name"] != network
        || fields["Labels"]["org.luminovia.portal"] != id
        || fields["Labels"]["org.luminovia.portal.network"] != "loopback-v1"
        || fields["Driver"] != "bridge"
        || fields["Options"]["com.docker.network.bridge.host_binding_ipv4"] != "127.0.0.1"
        || fields["EnableIPv6"] != false
    {
        return Err(INVALID);
    }
    let ids = docker(&[
        "ps",
        "--all",
        "--filter",
        &format!("label=com.supabase.cli.project={id}"),
        "--format",
        "{{.ID}}",
    ])
    .await?;
    let ids: Vec<_> = ids.lines().collect();
    if ids.is_empty()
        || ids.len() > 64
        || ids.iter().any(|value| {
            value.is_empty()
                || value.len() > 64
                || !value.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    {
        return Err(INVALID);
    }
    let mut inspect = vec![
        "inspect",
        "--type",
        "container",
        "--format",
        r#"{"Name":{{json .Name}},"Labels":{{json .Config.Labels}},"Networks":{{json .NetworkSettings.Networks}},"Ports":{{json .NetworkSettings.Ports}},"Running":{{json .State.Running}}}"#,
        "--",
    ];
    inspect.extend(ids.iter().copied());
    let containers = docker(&inspect).await?;
    if containers.lines().count() != ids.len() {
        return Err(INVALID);
    }
    let mut running = Vec::new();
    for line in containers.lines() {
        let fields: Value = serde_json::from_str(line).map_err(|_| INVALID)?;
        if !fields["Running"].as_bool().ok_or(INVALID)? {
            continue;
        }
        let networks = fields["Networks"].as_object().ok_or(INVALID)?;
        if fields["Labels"]["com.supabase.cli.project"] != id
            || networks.len() != 1
            || !networks.contains_key(&network)
        {
            return Err(INVALID);
        }
        if !fields["Ports"].is_null() {
            for bindings in fields["Ports"].as_object().ok_or(INVALID)?.values() {
                if bindings.is_null() {
                    continue;
                }
                for binding in bindings.as_array().ok_or(INVALID)? {
                    if !matches!(binding["HostIp"].as_str(), Some("127.0.0.1" | "::1")) {
                        return Err(INVALID);
                    }
                }
            }
        }
        running.push(fields["Name"].as_str().ok_or(INVALID)?.to_owned());
    }
    for service in ["db", "kong"] {
        if !running.contains(&format!("/supabase_{service}_{id}")) {
            return Err(INVALID);
        }
    }
    let upstream_port =
        parse_upstream_port(&read(&root.join(".local/gateway-upstream.port"))?).ok_or(INVALID)?;
    let published = docker(&["port", &format!("supabase_kong_{id}"), "8000/tcp"]).await?;
    if published.trim() != format!("127.0.0.1:{upstream_port}") {
        return Err(INVALID);
    }
    verify_local_gateway(port).await?;
    if let Some(mail) = mail {
        let published = docker(&["port", &format!("supabase_inbucket_{id}")]).await?;
        if !published
            .lines()
            .any(|line| line.ends_with(&format!(" -> 127.0.0.1:{mail}")))
        {
            return Err(INVALID);
        }
    }
    Ok(())
}

fn credentials(text: &str) -> Result<BTreeMap<&str, &str>, &'static str> {
    let mut found = BTreeMap::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
    {
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !matches!(
            key,
            "SUPABASE_URL" | "SUPABASE_ANON_KEY" | "SUPABASE_SERVICE_ROLE_KEY" | "E2E_PASSWORD"
        ) {
            continue;
        }
        let raw = raw.trim();
        let value = match raw.as_bytes().first() {
            Some(quote @ (b'\"' | b'\'')) => {
                let quote = char::from(*quote);
                let (value, rest) = raw[1..].split_once(quote).ok_or(CREDENTIALS)?;
                if !rest.trim().is_empty() && !rest.trim_start().starts_with('#') {
                    return Err(CREDENTIALS);
                }
                value
            }
            _ => raw.split('#').next().ok_or(CREDENTIALS)?.trim_end(),
        };
        if value.is_empty()
            || value.chars().any(char::is_control)
            || found.insert(key, value).is_some()
        {
            return Err(CREDENTIALS);
        }
    }
    Ok(found)
}

pub(super) async fn load(root: &Path) -> Result<Target, &'static str> {
    let config_file = read(&root.join("supabase/config.toml"))?;
    let id = config(&config_file, "", "project_id").ok_or(INVALID)?;
    let port = config(&config_file, "api", "port")
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or(INVALID)?;
    let origin = config(&config_file, "auth", "site_url").ok_or(INVALID)?;
    let sessions = env::var("LUMINOVIA_QA_LOAD_SESSIONS")
        .map_err(|_| INVALID)?
        .trim()
        .parse()
        .map_err(|_| INVALID)?;
    if !eligible(
        &id,
        port,
        &origin,
        &env::var("PORTAL_TEST_MODE").unwrap_or_default(),
        &env::var("PORTAL_DB_CONTAINER").unwrap_or_default(),
        sessions,
    ) {
        return Err(INVALID);
    }
    let mail = if env::var("PORTAL_TEST_RANDOM_SERVICE_PORTS").as_deref() == Ok("1") {
        Some(
            config(&config_file, "local_smtp", "port")
                .and_then(|value| value.parse::<u16>().ok())
                .filter(|port| *port > 0)
                .ok_or(INVALID)?,
        )
    } else {
        if port != 55321 {
            return Err(INVALID);
        }
        None
    };
    verify_docker_endpoint().await?;
    verify(root, &id, port, mail).await?;
    let origin = format!("http://127.0.0.1:{port}");
    let text = read(&root.join(".env.test.local")).map_err(|_| CREDENTIALS)?;
    let values = credentials(&text)?;
    let value = |name| values.get(name).copied().ok_or(CREDENTIALS);
    if value("SUPABASE_URL")? != origin {
        return Err(CREDENTIALS);
    }
    Ok(Target {
        base: Url::parse(&origin).map_err(|_| INVALID)?,
        anon: value("SUPABASE_ANON_KEY")?.to_owned(),
        service: value("SUPABASE_SERVICE_ROLE_KEY")?.to_owned(),
        password: value("E2E_PASSWORD")?.to_owned(),
        sessions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_canonical_disposable_stacks_are_eligible() {
        let id = "luminovia-portal-test-ab0123cd";
        let container = format!("supabase_db_{id}");
        assert!(eligible(id, 55321, ORIGIN, "1", &container, 15));
        assert!(eligible(id, 65000, ORIGIN, "1", &container, 25));
        assert!(!eligible(id, 54321, ORIGIN, "1", &container, 25));
        assert!(!eligible(id, 56321, ORIGIN, "1", &container, 25));
        assert!(!eligible(id, 55321, ORIGIN, "0", &container, 15));
        assert!(!eligible(id, 55321, ORIGIN, "1", &container, 16));
        assert!(!eligible(
            id,
            55321,
            "http://localhost:5273",
            "1",
            &container,
            15
        ));
        assert!(!eligible(id, 55321, ORIGIN, "1", "supabase_db_other", 15));
    }

    #[test]
    fn docker_context_must_resolve_locally() {
        assert!(local_docker_host("unix:///var/run/docker.sock"));
        assert!(local_docker_host("tcp://127.0.0.1:2376"));
        assert!(!local_docker_host("ssh://127.0.0.1"));
        assert!(!local_docker_host("tcp://docker.example.invalid:2376"));
        assert!(!local_docker_host(
            "tcp://127.0.0.1@docker.example.invalid:2376"
        ));
    }

    #[test]
    fn upstream_port_requires_unprivileged_numeric_value() {
        assert_eq!(parse_upstream_port("55329\n"), Some(55329));
        assert_eq!(parse_upstream_port("1024"), Some(1024));
        assert_eq!(parse_upstream_port("1023"), None);
        assert_eq!(parse_upstream_port("0"), None);
        assert_eq!(parse_upstream_port("invalid"), None);
    }

    #[test]
    fn settings_are_scoped_and_ambiguous_values_fail_closed() {
        let source = "project_id = \"luminovia-portal-test-ab0123cd\"\n[db]\nport = 55322\n[api]\nport = 55321\n[auth]\nsite_url = \"http://127.0.0.1:5273\"\n";
        assert_eq!(config(source, "api", "port").as_deref(), Some("55321"));
        assert_eq!(config(source, "auth", "site_url").as_deref(), Some(ORIGIN));
        assert!(
            credentials(
                "SUPABASE_URL=http://127.0.0.1:55321\nSUPABASE_URL=https://example.invalid"
            )
            .is_err()
        );
        assert_eq!(
            credentials("E2E_PASSWORD='a#b'").unwrap()["E2E_PASSWORD"],
            "a#b"
        );
    }
}
