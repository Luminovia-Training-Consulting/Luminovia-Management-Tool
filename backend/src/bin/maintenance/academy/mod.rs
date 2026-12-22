mod capacity {
    //! Host and Docker may share limits, as may several installation directories.
    use serde::Deserialize;
    use serde_json::{Value, json};
    const GIB: u128 = 1 << 30;

    #[derive(Deserialize)]
    struct Measurements {
        cores: [u64; 2],
        memory: [u64; 2],
        quota: String,
        disks: Option<[(String, String); 4]>,
    }

    fn pools(disks: [(String, String); 4], quota: u128) -> Option<Vec<Value>> {
        let mut pools: Vec<(u64, Vec<&str>, u128, u128)> = Vec::new();
        let requirements = [
            ("runtime", 2 * GIB),
            ("data", quota),
            ("backup", quota.checked_add(2 * GIB)?),
            ("docker", 6 * GIB),
        ];
        for ((device, free), (area, needed)) in disks.into_iter().zip(requirements) {
            let id = device.parse::<u64>().ok()?;
            let available = free.parse::<u128>().ok()?;
            if let Some((_, areas, minimum, total)) = pools.iter_mut().find(|p| p.0 == id) {
                areas.push(area);
                *minimum = (*minimum).min(available);
                *total = total.checked_add(needed)?;
            } else {
                pools.push((id, vec![area], available, needed));
            }
        }
        Some(pools.into_iter().map(|(_,areas,available,required)|json!({
        "areas":areas,"available_bytes":available.to_string(),"required_bytes":required.to_string(),
        "sufficient":available>=required
    })).collect())
    }

    pub(super) fn plan(bytes: &[u8]) -> Option<Value> {
        let facts: Measurements = serde_json::from_slice(bytes).ok()?;
        let cpu = facts.cores.into_iter().min()?;
        let ram = u128::from(facts.memory.into_iter().min()?);
        let minimum = 7 * GIB / 2;
        let disk = match facts
            .disks
            .and_then(|d| pools(d, facts.quota.parse().ok()?))
        {
            Some(filesystems) => {
                json!({"ok":filesystems.iter().all(|p|p["sufficient"]==true),"filesystems":filesystems})
            }
            None => json!({"ok":false}),
        };
        Some(json!({
            "cpu":{"ok":cpu>=2,"available":cpu,"minimum":2},
            "ram":{"ok":ram>=minimum,"available_bytes":ram.to_string(),"required_bytes":minimum.to_string()},
            "disk":disk
        }))
    }
}
mod database {
    use serde_json::{Value, json};

    pub(super) fn plan(input: &Value) -> Result<Value, &'static str> {
        if input.get("mode").and_then(Value::as_str) != Some("database") {
            return Err("academy_database_runtime_path");
        }
        let root = input
            .get("root")
            .and_then(Value::as_str)
            .ok_or("academy_database_runtime_path")?;
        if !root.starts_with('/')
            || root == "/"
            || root.contains("//")
            || root.ends_with('/')
            || root.split('/').any(|p| p == "." || p == "..")
        {
            return Err("academy_database_runtime_path");
        }
        let expected = input
            .get("expected")
            .ok_or("academy_database_runtime_release_mismatch")?;
        let id = expected
            .get("installation_id")
            .and_then(Value::as_str)
            .ok_or("academy_database_runtime_release_mismatch")?;
        let edition = expected
            .get("edition")
            .and_then(Value::as_str)
            .ok_or("academy_database_runtime_release_mismatch")?;
        let release = expected
            .get("release_commit")
            .and_then(Value::as_str)
            .ok_or("academy_database_runtime_release_mismatch")?;
        let project = format!("academy-{}", id.replace('-', ""));
        let identity = input
            .get("identity")
            .ok_or("academy_database_runtime_release_mismatch")?;
        let receipt = input
            .get("receipt")
            .ok_or("academy_database_runtime_release_mismatch")?;
        let runtime = input
            .get("runtime")
            .ok_or("academy_database_runtime_release_mismatch")?;
        let browser = format!("{root}/browser");
        let data = format!("{root}/data");
        let matches = identity["version"] == 1
            && identity["installation_id"] == id
            && identity["edition"] == edition
            && identity["compose_project"] == project
            && identity["browser_directory"] == browser
            && identity["data_directory"] == data
            && runtime["COMPOSE_PROJECT_NAME"] == project
            && runtime["ACADEMY_INSTALLATION_ID"] == id
            && runtime["ACADEMY_EDITION"] == edition
            && runtime["PORTAL_BACKEND_NETWORK"] == format!("{project}-backend")
            && runtime["PORTAL_DATA_DIR"] == data
            && runtime["PORTAL_WWW_DIR"] == browser
            && runtime["POSTGRES_DB"] == "postgres"
            && receipt["version"] == 1
            && receipt["state"] == "browser-staged"
            && receipt["release"]["installation_id"] == id
            && receipt["release"]["edition"] == edition
            && receipt["release"]["source_revision"] == release;
        if !matches {
            return Err("academy_database_runtime_release_mismatch");
        }
        Ok(json!({"project":project}))
    }
}
mod exchange {
    //! Decide replacement and renewal under the operator's maintenance lock.
    //! Inputs are receipts and digests only. Never accept a licence envelope here.
    use luminovia_backend::hex::is_lower_hex;
    use serde::Deserialize;
    use serde_json::{Value, json};

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct Exchange {
        previous: Value,
        receipt: Value,
        replace_revision: Option<String>,
        previous_digest: Option<String>,
    }

    pub(super) fn plan(input: Exchange) -> Result<Value, &'static str> {
        let bad_revision = "academy_install_replacement_revision";
        let mismatch = "academy_install_renewal_receipt_mismatch";
        let Exchange {
            previous,
            mut receipt,
            replace_revision,
            previous_digest,
        } = input;
        let old = &previous["release"];
        let new = &receipt["release"];
        let revision = new["source_revision"]
            .as_str()
            .filter(|s| is_lower_hex(s, 40))
            .ok_or(bad_revision)?;
        let expected = match (replace_revision.as_deref(), previous_digest.as_deref()) {
            (Some(replace), None) if is_lower_hex(replace, 40) && replace != revision => replace,
            (None, Some(digest)) if is_lower_hex(digest, 64) => revision,
            _ => return Err(bad_revision),
        };
        if previous["version"] != 1
            || previous["state"] != "browser-staged"
            || old["source_revision"] != expected
            || ["installation_id", "edition"]
                .iter()
                .any(|key| new[*key].as_str().is_none_or(str::is_empty) || old[*key] != new[*key])
        {
            return Err(bad_revision);
        }
        let Some(prior) = previous_digest else {
            return Ok(json!({"action":"replace"}));
        };
        // A renewal may change licence state but must preserve every other
        // release field, including the browser key and the package lock.
        let mut comparable = new.clone();
        comparable["licence_state"] = old.get("licence_state").ok_or(mismatch)?.clone();
        let digest = receipt["licence"]["sha256"]
            .as_str()
            .filter(|s| is_lower_hex(s, 64))
            .ok_or(mismatch)?;
        let current = previous["licence"]["sha256"] == digest;
        if &comparable != old
            || previous
                .get("brand_manifest_sha256")
                .is_some_and(|v| v != &receipt["brand_manifest_sha256"])
            || (previous.get("licence").is_some_and(|v| !v.is_null())
                && !current
                && previous["licence"]["sha256"] != prior)
        {
            return Err(mismatch);
        }
        receipt["release"] = old.clone();
        Ok(json!({"action":"renew","currentCandidate":current,"alreadyStaged":previous == receipt}))
    }
}
mod host {
    //! Deterministic host admission report from already captured host facts.
    use serde_json::{Map, Value, json};

    const INVALID: &str = "academy_host_input";

    pub(super) fn plan(v: &Value) -> Result<Value, &'static str> {
        let mut checks = Map::new();
        let mut failures = Vec::new();
        let mut check = |name: &str, ok: bool, mut details: Value| {
            details["ok"] = Value::Bool(ok);
            checks.insert(name.into(), details);
            if !ok {
                failures.push(json!(name));
            }
        };
        let flag = |name: &str| v[name].as_bool().ok_or(INVALID);
        let text = |name: &str| v[name].as_str().ok_or(INVALID);
        let platform = text("platform")?;
        let architecture = text("architecture")?;
        let linux = platform == "linux";
        let expected = match architecture {
            "x64" => Some("x86_64"),
            "arm64" => Some("aarch64"),
            _ => None,
        };
        check("linux", linux, json!({}));
        check(
            "architecture",
            expected.is_some(),
            json!({"architecture":architecture}),
        );
        if !linux || expected.is_none() {
            return Ok(report(checks, failures));
        }
        let distribution = v["distribution"].as_str().filter(|id| {
            id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                && id.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-')
                })
        });
        check(
            "os_distribution",
            distribution.is_some(),
            json!({"id":distribution}),
        );
        let private_runtime = flag("private_runtime")?;
        check("private_runtime", private_runtime, json!({}));
        if !private_runtime {
            return Ok(report(checks, failures));
        }

        let revision = v["revision"].as_str();
        let expected_revision = text("expected_revision")?;
        let clean = flag("clean")?;
        check(
            "reviewed_checkout",
            revision == Some(expected_revision) && clean,
            json!({}),
        );
        for (field, name) in [("flock", "flock"), ("age", "age")] {
            check(name, flag(field)?, json!({}));
        }
        let docker_arch = v["docker_arch"].as_str();
        let docker = docker_arch.is_some();
        check("local_rootful_docker", docker, json!({}));
        let compose = flag("compose")?;
        check("compose_configuration", docker && compose, json!({}));
        if let Some(actual) = docker_arch {
            check(
                "docker_architecture",
                Some(actual) == expected || actual == architecture,
                json!({}),
            );
            let measures = serde_json::to_vec(&v["capacity"]).map_err(|_| INVALID)?;
            if measures.len() > 16384 {
                return Err(INVALID);
            }
            let mut capacity = super::capacity::plan(&measures).ok_or(INVALID)?;
            for name in ["cpu", "ram", "disk"] {
                let details = capacity[name].take();
                check(name, details["ok"].as_bool().ok_or(INVALID)?, details);
            }
        }
        let listeners_ok = v["ingress"]["listeners"].is_string();
        let ingress = super::ingress::plan(&v["ingress"])?;
        let bindable = ingress
            .get("bindable")
            .and_then(Value::as_bool)
            .ok_or(INVALID)?;
        check("ingress_bind_address", bindable, json!({}));

        let ports = ingress.get("ports").cloned().ok_or(INVALID)?;
        let busy = ingress.get("busy").cloned().ok_or(INVALID)?;
        check(
            "ingress_ports",
            bindable && listeners_ok && busy.as_array().is_some_and(Vec::is_empty),
            json!({"ports":ports,"busy":busy}),
        );
        Ok(report(checks, failures))
    }

    fn report(checks: Map<String, Value>, failures: Vec<Value>) -> Value {
        json!({"version":1,"status":if failures.is_empty(){"verified"}else{"blocked"},"checks":checks,"failures":failures})
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn host_plan_succeeds_without_node_version_fields() {
            let rev = "a".repeat(40);
            let input = json!({
                "platform": "linux",
                "architecture": "x64",
                "distribution": "debian",
                "private_runtime": true,
                "revision": rev,
                "expected_revision": rev,
                "clean": true,
                "flock": true,
                "age": true,
                "docker_arch": "x86_64",
                "compose": true,
                "capacity": {
                    "cores": [4, 4],
                    "memory": [8_589_934_592_u64, 8_589_934_592_u64],
                    "quota": "5368709120",
                    "disks": [
                        ["1", "34359738368"],
                        ["1", "34359738368"],
                        ["1", "34359738368"],
                        ["1", "34359738368"]
                    ]
                },
                "ingress": {
                    "address": "127.0.0.1",
                    "local": ["127.0.0.1"],
                    "listeners": ""
                }
            });
            let report = plan(&input).expect("host plan should succeed without node fields");
            assert_eq!(report["status"], "verified");
            assert_eq!(report["failures"], json!([]));
            assert!(report["checks"].get("node_version").is_none());
        }

        #[test]
        fn host_plan_blocks_non_linux_and_busy_ports() {
            let non_linux = json!({
                "platform": "darwin",
                "architecture": "x64"
            });
            let res = plan(&non_linux).unwrap();
            assert_eq!(res["status"], "blocked");
            assert_eq!(res["failures"], json!(["linux"]));

            let rev = "a".repeat(40);
            let busy_ports = json!({
                "platform": "linux",
                "architecture": "x64",
                "distribution": "debian",
                "private_runtime": true,
                "revision": rev,
                "expected_revision": rev,
                "clean": true,
                "flock": true,
                "age": true,
                "docker_arch": "x86_64",
                "compose": true,
                "capacity": {
                    "cores": [4, 4],
                    "memory": [8_589_934_592_u64, 8_589_934_592_u64],
                    "quota": "5368709120",
                    "disks": [
                        ["1", "34359738368"],
                        ["1", "34359738368"],
                        ["1", "34359738368"],
                        ["1", "34359738368"]
                    ]
                },
                "ingress": {
                    "address": "127.0.0.1",
                    "local": ["127.0.0.1"],
                    "listeners": "LISTEN 0 128 0.0.0.0:443 0.0.0.0:*"
                }
            });
            let res = plan(&busy_ports).unwrap();
            assert_eq!(res["status"], "blocked");
            assert_eq!(res["failures"], json!(["ingress_ports"]));
        }
    }
}
mod ingress {
    use serde_json::{Value, json};
    use std::net::Ipv4Addr;

    const INVALID: &str = "academy_ingress_input";

    /// Plan the preflight bind-address and listener checks from captured host facts.
    pub(super) fn plan(input: &Value) -> Result<Value, &'static str> {
        let address = input
            .get("address")
            .and_then(Value::as_str)
            .ok_or(INVALID)?;
        let local = input
            .get("local")
            .and_then(Value::as_array)
            .ok_or(INVALID)?;
        let listeners = input.get("listeners").ok_or(INVALID)?;
        if local.iter().any(|v| !v.is_string()) || !(listeners.is_null() || listeners.is_string()) {
            return Err(INVALID);
        }
        let bindable = address.parse::<Ipv4Addr>().is_ok()
            && (address == "0.0.0.0" || local.iter().any(|item| item.as_str() == Some(address)));

        let mut busy = Vec::new();
        if let Some(output) = listeners.as_str() {
            for line in output.trim().lines() {
                let Some(endpoint) = line.split_whitespace().nth(3) else {
                    continue;
                };
                let Some((raw_host, raw_port)) = endpoint.rsplit_once(':') else {
                    continue;
                };
                let Ok(port) = raw_port.parse::<u16>() else {
                    continue;
                };
                if port != 80 && port != 443 {
                    continue;
                }
                let host = raw_host
                    .strip_prefix('[')
                    .and_then(|h| h.strip_suffix(']'))
                    .unwrap_or(raw_host);
                let host = host.strip_prefix("::ffff:").unwrap_or(host);
                let matches = host == address
                    || matches!(host, "*" | "::" | "0.0.0.0")
                    || (address == "0.0.0.0" && host.parse::<Ipv4Addr>().is_ok());
                if matches && !busy.contains(&port) {
                    busy.push(port);
                }
            }
        }
        busy.sort_unstable();
        Ok(json!({"bindable":bindable,"ports":[80,443],"busy":busy}))
    }
}
mod rate {
    //! Only the two licensed token counts may change during renewal.
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::{Value, json};

    fn rate(input: &Value) -> Option<u32> {
        input
            .as_u64()
            .filter(|v| (1..=9_007_199_254_740_991).contains(v))
            .map(|v| v.min(u64::from(u32::MAX)) as u32)
    }

    fn patch(bytes: &[u8], old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
        if bytes.len() > 16384 {
            return None;
        }
        let mut offset = 0;
        let mut lines = bytes.split_inclusive(|b| *b == b'\n').map(|raw| {
            let line = raw.strip_suffix(b"\n").unwrap_or(raw);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let end = offset + line.len();
            offset += raw.len();
            (line, end)
        });
        let mut output = None;
        while let Some((line, _)) = lines.next() {
            let Some(indent) = line.strip_suffix(b"stat_prefix: academy_licence") else {
                continue;
            };
            if indent.is_empty() || !indent.iter().all(|b| *b == b' ') {
                continue;
            }
            if output.is_some() || lines.next()?.0.strip_prefix(indent)? != b"token_bucket:" {
                return None;
            }
            let mut edited = Vec::with_capacity(bytes.len());
            let mut start = 0;
            for prefix in [b"  max_tokens: ".as_slice(), b"  tokens_per_fill: "] {
                let (line, end) = lines.next()?;
                let value = line.strip_prefix(indent)?.strip_prefix(prefix)?;
                if value != old {
                    return None;
                }
                edited.extend_from_slice(&bytes[start..end - value.len()]);
                edited.extend_from_slice(new);
                start = end;
            }
            edited.extend_from_slice(&bytes[start..]);
            output = Some(edited);
        }
        output
    }

    pub(super) fn plan(input: &Value) -> Option<Value> {
        let next = rate(&input["next"])?;
        if input["mode"] == "limit" {
            return Some(json!({"throughput":next}));
        }
        let old = match input["mode"].as_str()? {
            "renew" => rate(&input["installed"])?.to_string(),
            "template" => "ACADEMY_SIGNED_API_REQUESTS_PER_MINUTE".to_owned(),
            _ => return None,
        };
        let bytes = STANDARD.decode(input["policy"].as_str()?).ok()?;
        let patched = patch(&bytes, old.as_bytes(), next.to_string().as_bytes())?;
        Some(json!({"throughput":next,"policy":STANDARD.encode(patched)}))
    }
}
mod staging {
    use serde_json::{Value, json};

    fn path_inside(a: &str, b: &str) -> bool {
        a == b || a.strip_prefix(b).is_some_and(|tail| tail.starts_with('/'))
    }
    fn url(value: &str, root: bool) -> Option<(String, String)> {
        if !value.starts_with("https://")
            || value
                .bytes()
                .any(|b| !(b.is_ascii_alphanumeric() || b"._:/-".contains(&b)))
        {
            return None;
        }
        let parsed = reqwest::Url::parse(value).ok()?;
        let host = parsed.domain()?;
        let path = parsed.path();
        if host == "cms.luminovia.org"
            || host.len() > 253
            || !host.contains('.')
            || host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
            || (root && path != "/")
            || path.contains("//")
            || !path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/_-".contains(&b))
            || (parsed.as_str() != value && parsed.as_str() != format!("{value}/"))
        {
            return None;
        }
        Some((
            parsed.as_str().trim_end_matches('/').to_owned(),
            path.to_owned(),
        ))
    }

    pub(super) fn plan(input: &Value) -> Result<Value, &'static str> {
        let c = &input["config"];
        let invalid = "academy_staging_https_url";
        let (site, _) = url(c["portal_origin"].as_str().ok_or(invalid)?, true).ok_or(invalid)?;
        let (api, api_path) =
            url(c["api_base_url"].as_str().ok_or(invalid)?, false).ok_or(invalid)?;
        if url(input["public_url"].as_str().ok_or(invalid)?, false)
            .ok_or(invalid)?
            .0
            != api
        {
            return Err("academy_staging_public_url_mismatch");
        }
        let smtp = &c["smtp"];
        if smtp["mode"] == "provider"
            && (smtp["port"] == 465) != (smtp["security"] == "implicit_tls")
        {
            return Err("academy_staging_smtp_policy");
        }
        let infra =
            environment(c, smtp, site, api, api_path).ok_or("academy_staging_target_collision")?;
        match input.get("verified") {
            None => Ok(infra),
            Some(facts) => release(c, facts, infra),
        }
    }

    fn environment(
        c: &Value,
        smtp: &Value,
        site: String,
        api: String,
        api_path: String,
    ) -> Option<Value> {
        let project = c.get("compose_project")?.as_str()?;
        let network = c.get("backend_network")?.as_str()?;
        let data = c.get("data_directory")?.as_str()?;
        let backup = c.get("backup_directory")?.as_str()?;
        let reserved = ["/opt/luminovia-portal", "/var/backups/luminovia-complete"];
        if site == api
            || [project, network].iter().any(|n| {
                [
                    "luminovia-supabase",
                    "luminovia-portal",
                    "luminovia-portal-backend",
                ]
                .contains(n)
            })
            || path_inside(backup, data)
            || path_inside(data, backup)
            || [data, backup].iter().any(|p| {
                reserved
                    .iter()
                    .any(|r| path_inside(p, r) || path_inside(r, p))
            })
        {
            return None;
        }
        let id = c.get("installation_id")?.as_str()?.replace('-', "");
        let verify = format!("{}/auth/v1/verify", api_path.trim_end_matches('/'));
        let redirects = json!([
            format!("{site}/auth/callback"),
            format!("{site}/auth/password")
        ]);
        let env = json!({"PORTAL_APP_ORIGIN":site,"PORTAL_ALLOWED_ORIGINS":site,"PORTAL_MAIL_TEMPLATE_ORIGIN":site,
      "PORTAL_BACKEND_NETWORK":network,"PORTAL_DATA_DIR":data,"PORTAL_INVITES_ENABLED":"false","PORTAL_WEBSITE_ENQUIRIES_ENABLED":"false",
      "SUPABASE_PUBLIC_URL":api,"API_EXTERNAL_URL":format!("{api}/auth/v1"),"SITE_URL":site,"ADDITIONAL_REDIRECT_URLS":format!("{site}/auth/callback,{site}/auth/password"),
      "MAILER_URLPATHS_INVITE":verify,"MAILER_URLPATHS_CONFIRMATION":verify,"MAILER_URLPATHS_RECOVERY":verify,"MAILER_URLPATHS_EMAIL_CHANGE":verify,
      "SMTP_ADMIN_EMAIL":smtp.get("sender_email")?,"SMTP_SENDER_NAME":smtp.get("sender_name")?,"GLOBAL_S3_BUCKET":format!("academy-{id}-files"),"STORAGE_TENANT_ID":format!("academy-{id}"),"REGION":c.get("data_region")?});
        Some(
            json!({"site":site,"api":api,"redirects":redirects,"verifyPath":verify,"environment":env}),
        )
    }

    // The operator checks signatures and browser bytes locally. Only public
    // metadata reaches this planner. An inactive renewal can finish an already
    // committed exchange, never grant a new licence.
    fn release(c: &Value, facts: &Value, infra: Value) -> Result<Value, &'static str> {
        match facts["licence_state"].as_str() {
            Some("active") => (),
            Some("grace" | "expired") if facts["renewal"] == true => (),
            _ => return Err("academy_staging_inactive_licence"),
        }
        if facts["backend"] != infra["api"] {
            return Err("academy_staging_signed_backend_mismatch");
        }
        let invalid = "academy_plan_invalid";
        if facts["installation_id"] != c["installation_id"]
            || facts["edition"] != c["edition"]
            || facts["source_revision"] != c["release_commit"]
            || !facts["limits"].is_object()
        {
            return Err(invalid);
        }
        let select = |source: &Value, keys: &[&str]| -> Result<Value, &'static str> {
            let mut output = json!({});
            for key in keys {
                output[*key] = source
                    .get(*key)
                    .filter(|v| !v.is_null())
                    .ok_or(invalid)?
                    .clone();
            }
            Ok(output)
        };
        let release = select(
            facts,
            &[
                "installation_id",
                "edition",
                "source_revision",
                "package_lock_sha256",
                "archive_sha256",
                "licence_state",
                "browser_public_key_sha256",
            ],
        )?;
        let infrastructure = select(
            c,
            &[
                "compose_project",
                "backend_network",
                "data_directory",
                "backup_directory",
                "backup_retention_days",
                "data_region",
                "time_zone",
                "tls",
                "smtp",
            ],
        )?;
        let site = infra["site"].as_str().ok_or(invalid)?;
        let standard = facts["first_module"].as_str().ok_or(invalid)? == "lms-standard";
        let plan = json!({
            "version":1,"kind":"academy-staging-plan","state":"offline-preflight-verified","customer_ready":false,
            "release":release,"licensed_limits":facts["limits"],"infrastructure":infrastructure,
            "browser":{"origin":site,"api_base_url":infra["api"],"name":facts["name"],"language":facts["language"]},
            "auth":{"allowed_origins":[site],"redirect_urls":infra["redirects"],"mail_verify_path":infra["verifyPath"],
            "mail_template_urls":[format!("{site}/mail-templates/invite.html"),format!("{site}/mail-templates/recovery.html")]},
            "environment":infra["environment"],
            "pending":[
              "isolated runtime and persistent volume setup",
              "gateway public key, DNS, TLS and Auth callback checks",
              "branded Auth templates and SMTP acceptance",
              "reviewed migrations, licensed database and first administrator",
              "Storage, file validation, realtime, quota and health acceptance",
              "independent encrypted backup, restore and retained-data upgrade"
            ]
        });
        Ok(json!({"plan":plan,"standard":standard}))
    }
}
mod target {
    use serde_json::{Value, json};
    use std::ffi::OsString;

    pub(super) fn plan(input: &Value) -> Result<Value, &'static str> {
        let install = match input["mode"].as_str() {
            Some("database") => return super::database::plan(input),
            Some("host") => false,
            Some("install") => true,
            _ => return Err("academy_plan_invalid"),
        };
        let invalid = "academy_install_runtime_mismatch";
        let root = input["root"].as_str().ok_or("academy_runtime_path")?;
        let config = &input["config"];
        let identity = &input["identity"];
        let runtime = &input["runtime"];
        if install {
            if identity["version"] != 1
                || identity["browser_directory"] != format!("{root}/browser")
                || identity["data_directory"] != format!("{root}/data")
                || identity["backup_directory"] != format!("{root}/backups")
            {
                return Err("academy_install_runtime_identity");
            }
            for key in [
                "installation_id",
                "edition",
                "portal_origin",
                "api_base_url",
                "compose_project",
                "backend_network",
                "data_directory",
                "backup_directory",
            ] {
                if config[key].as_str().is_none() || config[key] != identity[key] {
                    return Err("academy_install_target_mismatch");
                }
            }
        } else {
            let args = [
                root,
                input["portal_origin"].as_str().ok_or(invalid)?,
                input["installation_id"].as_str().ok_or(invalid)?,
                input["edition"].as_str().ok_or(invalid)?,
            ]
            .map(OsString::from);
            let expected = super::describe(&args)?;
            let api = config["api_base_url"].as_str().ok_or(invalid)?;
            if api.strip_suffix('/').unwrap_or(api) != expected.api_base_url
                || serde_json::to_value(expected).map_err(|_| invalid)? != *identity
                || [
                    "compose_project",
                    "backend_network",
                    "data_directory",
                    "backup_directory",
                ]
                .iter()
                .any(|key| config[*key] != identity[*key])
            {
                return Err(invalid);
            }
        }
        let origin = identity["portal_origin"].as_str().ok_or(invalid)?;
        let url = reqwest::Url::parse(origin).map_err(|_| invalid)?;
        let project = identity["compose_project"].as_str().ok_or(invalid)?;
        let api = identity["api_base_url"].as_str().ok_or(invalid)?;
        let publishable = input["publishable"]
            .as_str()
            .filter(|v| !v.is_empty())
            .ok_or(invalid)?;
        if runtime["PORTAL_DOMAIN"] != url.host_str().ok_or(invalid)?
            || runtime["SUPABASE_PUBLISHABLE_KEY"] != publishable
            || (install
                && (runtime["GLOBAL_S3_BUCKET"] != format!("{project}-files")
                    || runtime["STORAGE_TENANT_ID"] != project
                    || runtime["SITE_URL"] != origin
                    || runtime["API_EXTERNAL_URL"] != format!("{api}/auth/v1")))
        {
            return Err(invalid);
        }
        for (name, key) in [
            ("ACADEMY_INSTALLATION_ID", "installation_id"),
            ("ACADEMY_EDITION", "edition"),
            ("COMPOSE_PROJECT_NAME", "compose_project"),
            ("PORTAL_BACKEND_NETWORK", "backend_network"),
            ("PORTAL_DATA_DIR", "data_directory"),
            ("PORTAL_WWW_DIR", "browser_directory"),
            ("PORTAL_APP_ORIGIN", "portal_origin"),
            ("SUPABASE_PUBLIC_URL", "api_base_url"),
        ] {
            if identity[key].as_str().is_none_or(str::is_empty) || runtime[name] != identity[key] {
                return Err(invalid);
            }
        }
        Ok(json!({"ok":true}))
    }
}
#[path = "../../common/academy_runtime.rs"]
mod identity;
pub(crate) use identity::describe;
use std::{
    ffi::OsString,
    io::{self, Read},
};

pub(crate) fn run(args: &[OsString]) -> Result<(), &'static str> {
    let invalid = "academy_plan_invalid";
    let [cmd] = args else {
        return Err(invalid);
    };
    let limit = if cmd == "--academy-ingress" || cmd == "--academy-host" {
        2 * 1024 * 1024
    } else if cmd == "--academy-rate" {
        32768
    } else {
        16384
    };
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid)?;
    if bytes.len() as u64 > limit {
        return Err(invalid);
    }
    let value = if cmd == "--describe-academy-runtime" {
        let fields: [String; 4] = serde_json::from_slice(&bytes).map_err(|_| invalid)?;
        let args = fields.map(OsString::from);
        serde_json::to_value(describe(&args)?).map_err(|_| invalid)?
    } else if cmd == "--plan-academy-staging" {
        staging::plan(&serde_json::from_slice(&bytes).map_err(|_| invalid)?)?
    } else if cmd == "--academy-target" {
        target::plan(&serde_json::from_slice(&bytes).map_err(|_| invalid)?)?
    } else if cmd == "--academy-host" {
        host::plan(&serde_json::from_slice(&bytes).map_err(|_| invalid)?)?
    } else if cmd == "--academy-ingress" {
        ingress::plan(&serde_json::from_slice(&bytes).map_err(|_| invalid)?)?
    } else if cmd == "--academy-rate" {
        rate::plan(&serde_json::from_slice(&bytes).map_err(|_| invalid)?)
            .ok_or("academy_install_renewal_policy_mismatch")?
    } else if cmd == "--academy-exchange" {
        exchange::plan(serde_json::from_slice(&bytes).map_err(|_| invalid)?)?
    } else if cmd == "--academy-capacity" {
        capacity::plan(&bytes).ok_or(invalid)?
    } else {
        return Err(invalid);
    };
    println!("{value}");
    Ok(())
}
