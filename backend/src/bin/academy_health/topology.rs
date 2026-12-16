use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::net::Ipv4Addr;

pub(super) const PRIVATE: [&str; 8] = [
    "db",
    "auth",
    "rest",
    "realtime",
    "storage",
    "functions",
    "api-gw",
    "mail-relay",
];
pub(super) const INGRESS: [&str; 2] = ["api-ingress", "web"];
const OPTIONAL: [&str; 2] = ["mailpit", "notification-mail"];
const MISMATCH: &str = "ownership_mismatch";

fn ports(record: &Value, service: &str, context: &Value) -> bool {
    let Some(ports) = record["ports"].as_object() else {
        return record["ports"].is_null() && service != "web";
    };
    let mut published = 0;
    for (key, bindings) in ports {
        if bindings.is_null() {
            continue;
        }
        let Some(list) = bindings.as_array() else {
            return false;
        };
        if list.is_empty() {
            continue;
        }
        let Some(port) = key.strip_suffix("/tcp") else {
            return false;
        };
        if service != "web"
            || !matches!(port, "80" | "443")
            || list.len() != 1
            || list[0]["HostIp"] != context["bindAddress"]
            || list[0]["HostPort"] != port
        {
            return false;
        }
        published += 1;
    }
    if service == "web" {
        published == 2
            && context["bindAddress"]
                .as_str()
                .is_some_and(|s| s.parse::<Ipv4Addr>().is_ok())
    } else {
        published == 0
    }
}

fn mounted(record: &Value, service: &str, context: &Value) -> bool {
    if !matches!(service, "db" | "storage" | "web" | "api-ingress") {
        return true;
    }
    let Some(binding) = context["boundMounts"][service].as_array() else {
        return false;
    };
    let [destination, source, writable] = binding.as_slice() else {
        return false;
    };
    let Some(mounts) = record["mounts"].as_array() else {
        return false;
    };
    let mut matching = mounts
        .iter()
        .filter(|m| m.get("Destination") == Some(destination));
    matching.next().is_some_and(|m| {
        m["Type"] == "bind" && m.get("Source") == Some(source) && m.get("RW") == Some(writable)
    }) && matching.next().is_none()
}

fn connected(record: &Value, service: &str, network: &str, auth_id: Option<&str>) -> bool {
    let private = record["networks"]
        .as_object()
        .is_some_and(|n| n.len() == 1 && n.contains_key(network));
    match record.get("networkMode") {
        // Older inspectors did not project HostConfig.NetworkMode.
        None => private,
        Some(mode) if mode == network => private,
        Some(mode) if service == "mail-relay" => {
            // Docker can omit network attachments when sharing Auth's namespace.
            // Require a full container ID; a name or ID prefix can be reassigned.
            let Some(target) = mode.as_str().and_then(|s| s.strip_prefix("container:")) else {
                return false;
            };
            auth_id == Some(target)
                && (private
                    || record
                        .get("networks")
                        .is_some_and(|n| n.is_null() || n.as_object().is_some_and(Map::is_empty)))
        }
        _ => false,
    }
}

fn state(
    record: &Value,
    service: &str,
    context: &Value,
    network: &str,
    auth_id: Option<&str>,
) -> &'static str {
    if record["project"] != context["project"]
        || !record["id"]
            .as_str()
            .is_some_and(luminovia_backend::upload_policy::canonical_sha256)
        || !record["image"]
            .as_str()
            .and_then(|s| s.rsplit_once("@sha256:"))
            .is_some_and(|(_, hash)| luminovia_backend::upload_policy::canonical_sha256(hash))
    {
        return MISMATCH;
    }
    if record["status"] != "running" {
        return "stopped";
    }
    if !connected(record, service, network, auth_id)
        || !super::mail::matches(record, service, context)
        || !ports(record, service, context)
        || !mounted(record, service, context)
    {
        return MISMATCH;
    }
    if INGRESS.contains(&service) || service == "notification-mail" {
        "running"
    } else if record["health"] == "healthy" {
        "healthy"
    } else {
        "unhealthy"
    }
}

pub(super) fn evaluate(input: &Value) -> Option<Value> {
    let native = crate::academy_registry::runtime_profile::native(input)?;
    let context = input.get("context")?;
    let project = context.get("project")?.as_str()?;
    let network = format!("{project}-backend");
    let mut ingress = input.get("expectIngress")?.as_bool()?;
    let notifications = match context.get("notificationsEnabled") {
        Some(flag) if !native => Some(flag.as_bool()?),
        _ => None,
    };
    let mut index = HashMap::new();
    let mut ids = HashMap::new();
    let mut recognised = true;
    for record in input.get("records")?.as_array()? {
        let name = record["service"].as_str().unwrap_or_default();
        if native && matches!(name, "functions" | "notification-mail") {
            return None;
        }
        recognised &=
            (PRIVATE.contains(&name) || INGRESS.contains(&name) || OPTIONAL.contains(&name))
                && record["project"] == project;
        ingress |= INGRESS.contains(&name) && record["status"] == "running";
        if let Some(id) = record["id"].as_str()
            && let Some(previous) = ids.insert(id, name)
        {
            index.insert(previous, None);
            index.insert(name, None);
            recognised = false;
        } else if index.insert(name, Some(record)).is_some() {
            index.insert(name, None);
            recognised = false;
        }
    }
    // Resolve only after indexing all records, so duplicate owners and the
    // order in which Docker returned the containers cannot influence trust.
    let auth_id = index.get("auth").copied().flatten().and_then(|auth| {
        match state(auth, "auth", context, &network, None) {
            "healthy" | "unhealthy" => auth["id"].as_str(),
            _ => None,
        }
    });
    let mut services = Map::new();
    for name in PRIVATE
        .into_iter()
        .filter(|name| !native || *name != "functions")
        .chain(OPTIONAL.into_iter().filter(|s| {
            index.contains_key(s) || (*s == "notification-mail" && notifications == Some(true))
        }))
        .chain(INGRESS.into_iter().filter(|_| ingress))
    {
        let result = match index.get(name) {
            None => "missing",
            Some(None) => MISMATCH,
            Some(Some(record)) => state(record, name, context, &network, auth_id),
        };
        if name == "notification-mail"
            && let Some(enabled) = notifications
        {
            recognised &= enabled == (result == "running");
        }
        recognised &= result != MISMATCH;
        services.insert(name.to_owned(), json!(result));
    }
    let mut result =
        json!({"services":services,"topology":if recognised{"recognised"}else{MISMATCH}});
    if native {
        result["runtime_schema"] = json!(5);
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(service: &str, id: &str) -> Value {
        json!({
            "service": service,
            "project": "academy-test",
            "id": id.repeat(64),
            "image": format!("fixture@sha256:{}", "a".repeat(64)),
            "status":"running", "health":"healthy",
            "networkMode":"academy-test-backend", "networks":{"academy-test-backend":{}}, "ports":{}
        })
    }

    fn fixture() -> Value {
        let mut relay = record("mail-relay", "b");
        relay["networkMode"] = json!(format!("container:{}", "a".repeat(64)));
        relay["networks"] = json!({});
        json!({"expectIngress":false,"context":{"project":"academy-test"},
               "records":[relay,record("auth","a")]})
    }

    #[test]
    fn relay_shares_only_the_exact_running_auth_namespace() {
        let good = fixture();
        let state = |input: &Value| evaluate(input).unwrap()["services"]["mail-relay"].clone();
        assert_eq!(state(&good), "healthy");
        for (index, key, value) in [
            (0, "networkMode", json!("container:aaaa")),
            (
                0,
                "networkMode",
                json!(format!("container:{}", "c".repeat(64))),
            ),
            (0, "networkMode", json!("host")),
            (0, "networks", json!({"foreign":{}})),
            (
                1,
                "networks",
                json!({"academy-test-backend":{}, "public":{}}),
            ),
            (1, "networkMode", json!("host")),
            (1, "project", json!("other")),
            (1, "status", json!("exited")),
            (1, "ports", json!({"25/tcp":[{"HostPort":"25"}]})),
            (0, "ports", json!({"25/tcp":[{"HostPort":"25"}]})),
        ] {
            let mut bad = good.clone();
            bad["records"][index][key] = value;
            assert_eq!(state(&bad), MISMATCH, "{index} {key}");
        }
        let mut absent = good.clone();
        absent["records"].as_array_mut().unwrap().pop();
        assert_eq!(state(&absent), MISMATCH);
        for duplicate in [record("auth", "c"), record("rest", "a")] {
            let mut bad = good.clone();
            bad["records"].as_array_mut().unwrap().push(duplicate);
            assert_eq!(state(&bad), MISMATCH);
            assert_eq!(evaluate(&bad).unwrap()["topology"], MISMATCH);
        }
    }

    #[test]
    fn private_and_legacy_direct_networks_still_require_the_project_network() {
        let mut input = fixture();
        input["records"][0] = record("mail-relay", "b");
        assert_eq!(evaluate(&input).unwrap()["topology"], "recognised");
        for record in input["records"].as_array_mut().unwrap() {
            record.as_object_mut().unwrap().remove("networkMode");
        }
        assert_eq!(evaluate(&input).unwrap()["topology"], "recognised");
        input["records"][0]["networks"] = json!({});
        assert_eq!(evaluate(&input).unwrap()["topology"], MISMATCH);
    }

    #[test]
    fn notification_worker_must_follow_the_explicit_runtime_setting() {
        let mut input = fixture();
        let recognised = |input: &Value| evaluate(input).unwrap()["topology"] == "recognised";
        assert!(recognised(&input));
        input["context"]["notificationsEnabled"] = json!(true);
        assert!(!recognised(&input));
        assert_eq!(
            evaluate(&input).unwrap()["services"]["notification-mail"],
            "missing"
        );
        input["records"]
            .as_array_mut()
            .unwrap()
            .push(record("notification-mail", "c"));
        assert!(recognised(&input));
        input["context"]["notificationsEnabled"] = json!(false);
        assert!(!recognised(&input));
        input["records"][2]["status"] = json!("exited");
        assert!(recognised(&input));
        input["context"]["notificationsEnabled"] = json!(true);
        assert!(!recognised(&input));
        input["context"]
            .as_object_mut()
            .unwrap()
            .remove("notificationsEnabled");
        assert!(recognised(&input));
    }
}
