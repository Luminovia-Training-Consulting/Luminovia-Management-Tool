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

fn state(record: &Value, service: &str, context: &Value, network: &str) -> &'static str {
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
    if !record["networks"]
        .as_object()
        .is_some_and(|n| n.len() == 1 && n.contains_key(network))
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
    let mut index = HashMap::new();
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
        index
            .entry(name)
            .and_modify(|v| *v = None)
            .or_insert(Some(record));
    }
    let mut services = Map::new();
    for name in PRIVATE
        .into_iter()
        .filter(|name| !native || *name != "functions")
        .chain(OPTIONAL.into_iter().filter(|s| index.contains_key(s)))
        .chain(INGRESS.into_iter().filter(|_| ingress))
    {
        let result = match index.get(name) {
            None => "missing",
            Some(None) => MISMATCH,
            Some(Some(record)) => state(record, name, context, &network),
        };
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
