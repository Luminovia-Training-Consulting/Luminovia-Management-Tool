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
            && id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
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
