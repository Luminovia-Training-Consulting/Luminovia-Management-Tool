//! Candidate Compose rendering, database option tuning, and isolation boundary checks.

use super::{
    CandidatePorts, CandidateScope, LEGACY_CLAMAV_AMD64_IMAGE, OWNERSHIP_LABEL,
    config::{relative_from, write_private_file},
    process::{ChildCommand, run_child},
};
use crate::maintenance::daily_updates::is_immutable_image_pin;
use luminovia_domain::hex::is_lower_hex;
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, fs, path::Path};

const EXPECTED_SERVICES: [&str; 8] = [
    "api-gw", "auth", "db", "mailpit", "realtime", "rest", "storage", "web",
];

#[cfg(test)]
pub(super) fn expected_service_names() -> &'static [&'static str] {
    &EXPECTED_SERVICES
}

pub(super) fn is_candidate_project_name(project: &str) -> bool {
    project
        .strip_prefix("luminovia-portal-test-")
        .is_some_and(|hex| is_lower_hex(hex, 24))
}

fn parse_positive_u64(value: Option<&Value>) -> Option<u64> {
    match value {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s))
            if !s.is_empty() && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()) =>
        {
            s.parse::<u64>().ok()
        }
        _ => None,
    }
}

/// Adjust only the in-memory Compose command for the owned verification database.
pub(crate) fn candidate_database_command(command: Option<&[String]>) -> Option<Vec<String>> {
    let cmd = command?;
    if cmd.first().map(String::as_str) != Some("postgres") {
        return Some(cmd.to_vec());
    }
    Some(
        cmd.iter()
            .enumerate()
            .map(|(index, argument)| {
                if index > 0 && cmd[index - 1] == "-c" {
                    if matches!(
                        argument.as_str(),
                        "log_min_messages=fatal" | "log_min_messages=warning"
                    ) {
                        return "log_min_messages=log".to_owned();
                    }
                    if matches!(
                        argument.as_str(),
                        "shared_buffers=1GB" | "shared_buffers=1536MB"
                    ) {
                        return "shared_buffers=256MB".to_owned();
                    }
                    if matches!(
                        argument.as_str(),
                        "effective_cache_size=3GB" | "effective_cache_size=4GB"
                    ) {
                        return "effective_cache_size=1GB".to_owned();
                    }
                    if let Some(val) = argument.strip_prefix("max_connections=")
                        && val.parse::<u32>().ok().is_some_and(|n| n < 120)
                    {
                        return "max_connections=120".to_owned();
                    }
                }
                argument.clone()
            })
            .collect(),
    )
}

/// Leave room for concurrent Auth, claims and retained-data probes in the disposable stack.
pub(crate) fn candidate_database_options(database: &Value) -> Value {
    let mut obj = database.as_object().cloned().unwrap_or_default();
    if let Some(cmd_arr) = database.get("command").and_then(Value::as_array) {
        let cmd_vec: Vec<String> = cmd_arr
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        if cmd_vec.len() == cmd_arr.len()
            && let Some(updated) = candidate_database_command(Some(&cmd_vec))
        {
            obj.insert("command".to_owned(), json!(updated));
        }
    }
    let candidate_minimum = 1024u64.pow(3);
    let candidate_maximum = 1536u64 * 1024 * 1024;
    if let Some(b) = parse_positive_u64(database.get("mem_limit")) {
        if b > 0 && b < candidate_minimum {
            obj.insert("mem_limit".to_owned(), json!(candidate_minimum));
        } else if b > candidate_maximum {
            obj.insert("mem_limit".to_owned(), json!(candidate_maximum));
        }
    }
    let shm_maximum = 256u64 * 1024 * 1024;
    if let Some(shm) = parse_positive_u64(database.get("shm_size"))
        && shm > shm_maximum
    {
        obj.insert("shm_size".to_owned(), json!(shm_maximum));
    }
    let pids_minimum = 1024u64;
    if let Some(limit) = parse_positive_u64(database.get("pids_limit"))
        && limit > 0
        && limit < pids_minimum
    {
        obj.insert("pids_limit".to_owned(), json!(pids_minimum));
    }
    Value::Object(obj)
}

/// Verify project name, ports, mounts and private configuration before starting the isolated candidate.
pub(crate) fn assert_candidate_configuration(
    configuration: &Value,
    scope: &CandidateScope,
    archived_baseline: bool,
) -> Result<(), String> {
    if !is_candidate_project_name(&scope.project) {
        return Err("Invalid candidate project identity.".to_owned());
    }
    if scope.network != format!("{}-backend", scope.project) {
        return Err("Invalid candidate network name.".to_owned());
    }
    if !scope.directory.is_absolute() {
        return Err("Candidate directory must be absolute.".to_owned());
    }
    let services = configuration["services"]
        .as_object()
        .ok_or_else(|| "Missing services map.".to_owned())?;
    let actual_services: Vec<String> = services.keys().cloned().collect();
    let mut expected: Vec<String> = EXPECTED_SERVICES.iter().map(|s| (*s).to_owned()).collect();
    if archived_baseline {
        for legacy in ["clamav", "functions", "mail-relay"] {
            if services.contains_key(legacy) {
                expected.push(legacy.to_owned());
            }
        }
    }
    expected.sort();
    if actual_services != expected {
        return Err("Candidate service list mismatch.".to_owned());
    }

    let networks = configuration["networks"]
        .as_object()
        .ok_or_else(|| "Missing networks map.".to_owned())?;
    let net_keys: Vec<&String> = networks.keys().collect();
    if net_keys.len() != 1
        || net_keys[0] != "backend"
        || networks["backend"]["name"].as_str() != Some(scope.network.as_str())
    {
        return Err("Candidate network configuration mismatch.".to_owned());
    }

    let volumes = configuration["volumes"]
        .as_object()
        .ok_or_else(|| "Missing volumes map.".to_owned())?;

    for (name, service) in services {
        let image = service["image"].as_str().unwrap_or("");
        if !is_immutable_image_pin(image) {
            return Err("Candidate images must be immutable.".to_owned());
        }
        if service["labels"][OWNERSHIP_LABEL].as_str() != Some(scope.project.as_str()) {
            return Err("Service missing candidate ownership label.".to_owned());
        }
        if service["privileged"].as_bool() == Some(true)
            || service
                .get("pid")
                .is_some_and(|v| !matches!(v, Value::Null | Value::Bool(false)))
        {
            return Err("Privileged or host-pid services are forbidden.".to_owned());
        }
        if name == "mail-relay" && service["network_mode"].as_str() == Some("service:auth") {
            if service.get("networks").is_some_and(|v| !v.is_null()) {
                return Err("mail-relay in service:auth mode must not attach networks.".to_owned());
            }
        } else {
            if service.get("network_mode").is_some_and(|v| !v.is_null()) {
                return Err("Unexpected network_mode on service.".to_owned());
            }
            let svc_nets = service["networks"]
                .as_object()
                .ok_or_else(|| "Service missing networks.".to_owned())?;
            if svc_nets.len() != 1 || !svc_nets.contains_key("backend") {
                return Err("Service must connect only to backend network.".to_owned());
            }
        }
        if let Some(ports) = service.get("ports").and_then(Value::as_array) {
            for port in ports {
                if port["host_ip"].as_str() != Some("127.0.0.1") {
                    return Err("Candidate ports must stay loopback-only.".to_owned());
                }
                let published = port["published"]
                    .as_u64()
                    .or_else(|| port["published"].as_str().and_then(|s| s.parse().ok()))
                    .unwrap_or(0);
                if published <= 1024 {
                    return Err("Candidate ports must be unprivileged (> 1024).".to_owned());
                }
            }
        }
        if let Some(vols) = service.get("volumes").and_then(Value::as_array) {
            for vol in vols {
                let kind = vol["type"].as_str().unwrap_or("");
                if kind == "bind" {
                    let src = vol["source"].as_str().unwrap_or("");
                    let rel = relative_from(&scope.directory, Path::new(src))
                        .ok_or_else(|| "A bind escapes candidate scratch.".to_owned())?;
                    let rel_str = rel.to_string_lossy();
                    if rel_str.is_empty() || rel_str.starts_with("..") || rel.is_absolute() {
                        return Err("A bind escapes candidate scratch.".to_owned());
                    }
                    if src.contains("docker.sock") {
                        return Err("Docker socket bind mount is forbidden.".to_owned());
                    }
                } else if kind == "volume" {
                    let src = vol["source"].as_str().unwrap_or("");
                    if !volumes.contains_key(src) {
                        return Err("Unknown named volume.".to_owned());
                    }
                } else {
                    return Err("Unsupported volume type.".to_owned());
                }
            }
        }
    }

    let web_ports = services["web"]["ports"]
        .as_array()
        .map(Vec::len)
        .unwrap_or(0);
    if web_ports != 3 {
        return Err("Web service must expose exactly 3 loopback ports.".to_owned());
    }
    for name in expected.iter().filter(|n| n.as_str() != "web") {
        let count = services[name]["ports"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0);
        if count != 0 {
            return Err(format!("Service {name} must not expose ports."));
        }
    }
    for vol in volumes.values() {
        let vname = vol["name"].as_str().unwrap_or("");
        if !vname.starts_with(&format!("{}_", scope.project))
            || vol["labels"][OWNERSHIP_LABEL].as_str() != Some(scope.project.as_str())
            || vol["external"].as_bool() == Some(true)
        {
            return Err("Invalid candidate volume ownership.".to_owned());
        }
    }

    let auth_env = &services["auth"]["environment"];
    let relay = services.get("mail-relay");
    if let Some(relay_svc) = relay
        && relay_svc["network_mode"].as_str() == Some("service:auth")
    {
        let user = auth_env["GOTRUE_SMTP_USER"].as_str().unwrap_or("");
        let pass = auth_env["GOTRUE_SMTP_PASS"].as_str().unwrap_or("");
        if auth_env["GOTRUE_SMTP_HOST"].as_str() != Some("127.0.0.1")
            || auth_env["GOTRUE_SMTP_PORT"].as_str() != Some("2525")
            || relay_svc["environment"]["PORTAL_MAIL_RELAY_CAPTURE_PENDING"].as_str()
                != Some("true")
            || user.is_empty()
            || pass.is_empty()
            || relay_svc["environment"]["PORTAL_MAIL_RELAY_USERNAME"].as_str() != Some(user)
            || relay_svc["environment"]["PORTAL_MAIL_RELAY_PASSWORD"].as_str() != Some(pass)
        {
            return Err("Invalid mail-relay auth loop configuration.".to_owned());
        }
    } else if auth_env["GOTRUE_SMTP_HOST"].as_str() != Some("mailpit") {
        return Err("Auth SMTP host must point to mailpit.".to_owned());
    }
    if services["mailpit"]["environment"]["MP_SMTP_AUTH_ACCEPT_ANY"].as_str() != Some("true") {
        return Err("Mailpit must accept local candidate SMTP.".to_owned());
    }
    if let Some(relay_svc) = relay {
        let cap_drop = relay_svc["cap_drop"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        if relay_svc["read_only"].as_bool() != Some(true)
            || relay_svc["user"].as_str() != Some("10001:10001")
            || cap_drop != ["ALL"]
            || relay_svc["environment"]["PORTAL_MAIL_RELAY_API_URL"].as_str()
                != Some("http://api-gw:8000/rest/v1")
            || relay_svc["environment"]["PORTAL_MAIL_RELAY_SERVICE_KEY"]
                .as_str()
                .is_none_or(str::is_empty)
        {
            return Err("Invalid mail-relay hardening configuration.".to_owned());
        }
    }
    if services["db"]["container_name"].as_str() != Some(&format!("supabase_db_{}", scope.project))
    {
        return Err("Database container_name mismatch.".to_owned());
    }
    Ok(())
}

pub(super) struct CandidateConfigParams<'a> {
    pub(super) scratch: &'a Path,
    pub(super) env_file: &'a Path,
    pub(super) compose_file: &'a Path,
    pub(super) scope: &'a CandidateScope,
    pub(super) ports: CandidatePorts,
    pub(super) server_env: &'a BTreeMap<String, String>,
    pub(super) environment: &'a BTreeMap<String, String>,
    pub(super) secrets: &'a [String],
    pub(super) archived: bool,
}

pub(super) async fn render_candidate_configuration(
    params: CandidateConfigParams<'_>,
) -> Result<Value, String> {
    let CandidateConfigParams {
        scratch,
        env_file,
        compose_file,
        scope,
        ports,
        server_env,
        environment,
        secrets,
        archived,
    } = params;
    let templates = scratch.join("deploy/hostinger/mail-templates");
    fs::create_dir_all(&templates).map_err(|e| e.to_string())?;
    for name in ["invite", "recovery"] {
        fs::copy(
            scratch.join(format!("supabase/templates/{name}.html")),
            templates.join(format!("{name}.html")),
        )
        .map_err(|e| e.to_string())?;
    }
    let caddy_path = scratch.join("deploy/hostinger/Caddyfile");
    let use_host_gateway = !scratch.join("supabase/functions").is_dir();
    let mut caddy = fs::read_to_string(&caddy_path)
        .map_err(|e| e.to_string())?
        .replace("admin off", "admin off\n auto_https off")
        .replace(
            "{$PORTAL_DOMAIN} {",
            "https://:8443 {\n tls /certs/cert.pem /certs/key.pem",
        );
    if caddy.contains("{$PORTAL_DOMAIN} {") {
        return Err("Failed to adapt candidate Caddyfile.".to_owned());
    }
    if use_host_gateway {
        let public_api_line =
            "@publicApi path /auth/v1/* /rest/v1/* /realtime/v1/* /storage/v1/* /functions/v1/*";
        if !caddy.contains(public_api_line) {
            return Err("Failed to adapt candidate Caddyfile @publicApi matcher.".to_owned());
        }
        caddy = caddy.replace(
            public_api_line,
            "@publicFunctions path /functions/v1/* /rest/v1/rpc/portal_bootstrap\n\t\t\t\treverse_proxy @publicFunctions unix//run/candidate-functions/http.sock {\n\t\t\t\t\theader_up -Referer\n\t\t\t\t\ttransport http {\n\t\t\t\t\t\tdial_timeout 5s\n\t\t\t\t\t\tresponse_header_timeout 180s\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t\t@publicApi {\n\t\t\t\t\tpath /auth/v1/* /rest/v1/* /realtime/v1/* /storage/v1/*\n\t\t\t\t\tnot path /rest/v1/rpc/portal_bootstrap\n\t\t\t\t}",
        );
    }
    let api_block = if use_host_gateway {
        "https://:8444 {\n tls /certs/cert.pem /certs/key.pem\n handle /functions/v1/* {\n  reverse_proxy unix//run/candidate-functions/http.sock\n }\n handle /rest/v1/rpc/portal_bootstrap {\n  reverse_proxy unix//run/candidate-functions/http.sock\n }\n reverse_proxy api:8000\n}"
    } else {
        "https://:8444 {\n tls /certs/cert.pem /certs/key.pem\n reverse_proxy api:8000\n}"
    };
    let full_caddy = format!(
        "{caddy}\n{api_block}\nhttps://:8445 {{\n tls /certs/cert.pem /certs/key.pem\n reverse_proxy mailpit:8025\n}}\nhttp://:8080 {{\n handle_path /mail-templates/* {{\n root * /mail-templates\n file_server\n }}\n}}\n"
    );
    fs::write(&caddy_path, full_caddy).map_err(|e| e.to_string())?;

    let mut rendered = Vec::new();
    for sub in ["deploy/hostinger/selfhost", "deploy/hostinger"] {
        let loc = scratch.join(sub);
        let out = run_child(ChildCommand {
            file: "docker",
            args: &[
                "compose".to_owned(),
                "--project-directory".to_owned(),
                loc.to_string_lossy().into_owned(),
                "--env-file".to_owned(),
                env_file.to_string_lossy().into_owned(),
                "-f".to_owned(),
                loc.join("compose.yml").to_string_lossy().into_owned(),
                "config".to_owned(),
                "--format".to_owned(),
                "json".to_owned(),
            ],
            cwd: scratch,
            env_map: environment,
            input: None,
            timeout_ms: 60_000,
            include_stderr: false,
            journal: false,
            secrets,
        })
        .await?;
        rendered.push(serde_json::from_str::<Value>(&out).map_err(|e| e.to_string())?);
    }
    let mut merged_services = Map::new();
    for cfg in &rendered {
        if let Some(svcs) = cfg["services"].as_object() {
            for (k, v) in svcs {
                merged_services.insert(k.clone(), v.clone());
            }
        }
    }
    if archived && merged_services.contains_key("clamav") && cfg!(target_arch = "x86_64") {
        merged_services["clamav"]["image"] = json!(LEGACY_CLAMAV_AMD64_IMAGE);
    }
    if merged_services
        .get("mail-relay")
        .and_then(|r| r["network_mode"].as_str())
        == Some("service:auth")
    {
        merged_services["mail-relay"]["environment"]["PORTAL_MAIL_RELAY_CAPTURE_PENDING"] =
            json!("true");
        merged_services["auth"]["environment"]["GOTRUE_SMTP_HOST"] = json!("127.0.0.1");
        merged_services["auth"]["environment"]["GOTRUE_SMTP_PORT"] = json!("2525");
        merged_services["auth"]["environment"]["GOTRUE_SMTP_USER"] = json!(
            server_env
                .get("MAIL_RELAY_USERNAME")
                .cloned()
                .unwrap_or_default()
        );
        merged_services["auth"]["environment"]["GOTRUE_SMTP_PASS"] = json!(
            server_env
                .get("MAIL_RELAY_PASSWORD")
                .cloned()
                .unwrap_or_default()
        );
    } else {
        merged_services["auth"]["environment"]["GOTRUE_SMTP_HOST"] = json!("mailpit");
        merged_services["auth"]["environment"]["GOTRUE_SMTP_PORT"] = json!("1025");
    }
    let mut vols = Map::new();
    for cfg in &rendered {
        if let Some(vmap) = cfg["volumes"].as_object() {
            for name in vmap.keys() {
                vols.insert(
                    name.clone(),
                    json!({
                        "name": format!("{}_{name}", scope.project),
                        "labels": { OWNERSHIP_LABEL: scope.project },
                    }),
                );
            }
        }
    }
    for svc in merged_services.values_mut() {
        svc["labels"][OWNERSHIP_LABEL] = json!(scope.project);
        svc["restart"] = json!("no");
        svc["ports"] = json!([]);
    }
    let mut db_opts = candidate_database_options(&merged_services["db"]);
    db_opts["container_name"] = json!(format!("supabase_db_{}", scope.project));
    if use_host_gateway {
        if !db_opts.get("volumes").is_some_and(Value::is_array) {
            db_opts["volumes"] = json!([]);
        }
        db_opts["volumes"]
            .as_array_mut()
            .ok_or_else(|| "Missing db volumes".to_owned())?
            .push(json!({
                "type": "bind",
                "source": scratch.join("runtime-data/pg-socket"),
                "target": "/var/run/postgresql",
                "read_only": false,
            }));
    }
    merged_services.insert("db".to_owned(), db_opts);
    merged_services["web"]["ports"] = json!([
        { "target": 8443, "published": ports.public.to_string(), "host_ip": "127.0.0.1", "protocol": "tcp" },
        { "target": 8444, "published": ports.api.to_string(), "host_ip": "127.0.0.1", "protocol": "tcp" },
        { "target": 8445, "published": ports.mail.to_string(), "host_ip": "127.0.0.1", "protocol": "tcp" },
    ]);
    merged_services["web"]["healthcheck"] = json!({
        "test": ["CMD-SHELL", "nc -z 127.0.0.1 8443 && nc -z 127.0.0.1 8080"],
        "interval": "30s",
        "timeout": "5s",
        "retries": 3,
        "start_period": "30s",
        "start_interval": "5s",
    });
    let web_vols = merged_services["web"]["volumes"]
        .as_array_mut()
        .ok_or_else(|| "Missing web volumes".to_owned())?;
    web_vols.push(json!({
        "type": "bind",
        "source": scratch.join("certs"),
        "target": "/certs",
        "read_only": true,
    }));
    if use_host_gateway {
        web_vols.push(json!({
            "type": "bind",
            "source": scratch.join("runtime-data/functions"),
            "target": "/run/candidate-functions",
            "read_only": false,
        }));
    }
    let config = json!({
        "name": scope.project,
        "services": Value::Object(merged_services),
        "networks": { "backend": { "external": true, "name": scope.network } },
        "volumes": Value::Object(vols),
    });
    assert_candidate_configuration(&config, scope, archived)?;
    let serialized = serde_json::to_string(&config).map_err(|e| e.to_string())?;
    write_private_file(compose_file, &serialized)?;
    Ok(config)
}
