//! Pure-Rust Academy OpenAPI contract & workflow index builder.

use super::AcademyError;
use super::contract_groups::{GROUPS, exceptions_json};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

const ACADEMY_OPENAPI_TEMPLATE: &str =
    include_str!("../../../../../src/contracts/academy-openapi.generated.json");
const ALIAS_PREFIX: &str = "/functions/v1/portal-api/v1/";
const RPC_PREFIX: &str = "/rest/v1/rpc/";

/// Normalize and validate an Academy backend URL for browser packaging.
pub fn normalize_backend_url(raw: &str) -> Result<String, AcademyError> {
    let parsed = reqwest::Url::parse(raw).map_err(|_| {
        AcademyError::new(
            "academy_browser_backend",
            "The browser API URL must be HTTPS or loopback without credentials, query or fragment.",
        )
    })?;
    let local_http = parsed.scheme() == "http"
        && matches!(parsed.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || (parsed.scheme() != "https" && !local_http)
    {
        return Err(AcademyError::new(
            "academy_browser_backend",
            "The browser API URL must be HTTPS or loopback without credentials, query or fragment.",
        ));
    }
    Ok(raw.trim_end_matches('/').to_owned())
}

/// Instantiate the Academy OpenAPI specification for `(backend_url, installation_id, edition, name)`.
pub fn academy_open_api(
    backend: &str,
    installation_id: Option<&str>,
    edition: &str,
    name: &str,
) -> Result<Value, AcademyError> {
    let mut doc: Value = serde_json::from_str(ACADEMY_OPENAPI_TEMPLATE)
        .map_err(|e| AcademyError::new("academy_contract", e.to_string()))?;
    let server_url = backend.trim_end_matches('/');
    doc["info"]["title"] = Value::String(format!("{name} API"));
    doc["servers"] = json!([{ "url": if server_url.is_empty() { "/" } else { server_url } }]);
    let id_schema = match installation_id {
        None => json!({ "type": "string", "format": "uuid" }),
        Some(id) => json!({ "const": id }),
    };
    let id_val = installation_id.map_or(Value::Null, |id| Value::String(id.to_owned()));
    doc["x-portal-installation"] = json!({
        "installation_id": id_val,
        "edition": edition,
        "customer_ready": false,
    });
    for path in [
        "/rest/v1/rpc/installation_capabilities",
        "/functions/v1/portal-api/v1/installation_capabilities",
    ] {
        if let Some(props) = doc.pointer_mut(&format!(
            "/paths/{}/get/responses/200/content/application~1json/schema/properties",
            path.replace('/', "~1")
        )) {
            props["installation_id"] = id_schema.clone();
            props["edition"] = json!({ "const": edition });
        }
    }
    Ok(doc)
}

fn is_valid_rpc_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn is_interactive_path_method(paths: &Map<String, Value>, path: &str, method: &str) -> bool {
    let rpc_name = if let Some(n) = path.strip_prefix(RPC_PREFIX) {
        n
    } else if let Some(n) = path.strip_prefix(ALIAS_PREFIX) {
        n
    } else {
        return false;
    };
    if !is_valid_rpc_name(rpc_name)
        || matches!(
            rpc_name,
            "issue_company_integration_key"
                | "issue_scoped_company_integration_key"
                | "academy_subscribe_course_webhook"
        )
    {
        return false;
    }
    let rpc_key = format!("{RPC_PREFIX}{rpc_name}");
    let Some(rpc_methods) = paths.get(&rpc_key).and_then(Value::as_object) else {
        return false;
    };
    let all_callable = rpc_methods
        .values()
        .all(|op| op.get("x-portal-document-only").and_then(Value::as_bool) != Some(true));
    if !all_callable {
        return false;
    }
    paths
        .get(path)
        .and_then(Value::as_object)
        .is_some_and(|m| m.contains_key(method))
}

/// Build `api/workflows.json` matching `academyWorkflowIndex` in `academy-workflows.ts`.
pub fn academy_workflow_index(doc: &Value) -> Result<Value, AcademyError> {
    let paths = doc
        .get("paths")
        .and_then(Value::as_object)
        .ok_or_else(|| AcademyError::new("academy_contract", "OpenAPI missing paths"))?;
    let mut op_index: HashMap<&str, (usize, usize)> = HashMap::new();
    let mut workflows: Vec<Value> = GROUPS
        .iter()
        .enumerate()
        .map(|(gi, group)| {
            let ops: Vec<Value> = group
                .operation_ids
                .iter()
                .enumerate()
                .map(|(oi, op_id)| {
                    op_index.insert(*op_id, (gi, oi));
                    json!({
                        "operationId": op_id,
                        "endpoints": [],
                    })
                })
                .collect();
            json!({
                "id": group.id,
                "title": { "de": group.title_de, "en": group.title_en },
                "operations": ops,
            })
        })
        .collect();
    let total_assigned: usize = GROUPS.iter().map(|g| g.operation_ids.len()).sum();
    if op_index.len() != total_assigned {
        return Err(AcademyError::new(
            "academy_contract",
            "Duplicate Academy workflow operation",
        ));
    }

    let mut native_post_ids: BTreeMap<&str, &str> = BTreeMap::new();
    for (path, methods) in paths {
        if let Some(op_id) = methods
            .get("post")
            .and_then(|op| op.get("operationId"))
            .and_then(Value::as_str)
        {
            native_post_ids.insert(path.as_str(), op_id);
        }
    }

    for (path, methods_val) in paths {
        let Some(methods) = methods_val.as_object() else {
            continue;
        };
        for (method, op) in methods {
            let Some(op_id) = op.get("operationId").and_then(Value::as_str) else {
                continue;
            };
            let original = if let Some(alias) = path.strip_prefix(ALIAS_PREFIX) {
                let rpc_key = format!("{RPC_PREFIX}{alias}");
                *native_post_ids.get(rpc_key.as_str()).ok_or_else(|| {
                    AcademyError::new(
                        "academy_contract",
                        format!("Missing Academy workflow for {op_id}"),
                    )
                })?
            } else {
                op_id
            };
            let &(gi, oi) = op_index.get(original).ok_or_else(|| {
                AcademyError::new(
                    "academy_contract",
                    format!("Missing Academy workflow for {op_id}"),
                )
            })?;
            let entry = &mut workflows[gi]["operations"][oi];
            if !path.starts_with(ALIAS_PREFIX)
                && let Some(props) = op
                    .pointer("/requestBody/content/application~1json/schema/properties")
                    .and_then(Value::as_object)
            {
                for arg in ["p_action", "action"] {
                    if let Some(vals) = props
                        .get(arg)
                        .and_then(|p| p.get("enum"))
                        .and_then(Value::as_array)
                        && vals.iter().all(Value::is_string)
                    {
                        entry["actions"] = json!({
                            "argument": arg,
                            "values": vals,
                        });
                    }
                }
            }
            let mut statuses: Vec<&str> = op
                .get("responses")
                .and_then(Value::as_object)
                .map(|r| r.keys().map(String::as_str).collect())
                .unwrap_or_default();
            statuses.sort();
            let interactive = is_interactive_path_method(paths, path, method);
            let endpoint = json!({
                "method": method.to_ascii_uppercase(),
                "path": path,
                "operationId": op_id,
                "statuses": statuses,
                "interactive": interactive,
            });
            if let Some(arr) = entry["endpoints"].as_array_mut() {
                arr.push(endpoint);
            }
        }
    }

    let mut seen_assigned = HashSet::new();
    for wf in &workflows {
        if let Some(ops) = wf["operations"].as_array() {
            for op in ops {
                let op_id = op["operationId"].as_str().unwrap_or("");
                seen_assigned.insert(op_id);
                if op["endpoints"].as_array().is_none_or(Vec::is_empty) {
                    return Err(AcademyError::new(
                        "academy_contract",
                        format!("Missing Academy operation for workflow: {op_id}"),
                    ));
                }
            }
        }
    }
    let exceptions = exceptions_json();
    if let Some(ex_arr) = exceptions.as_array() {
        for ex in ex_arr {
            if let Some(rel) = ex["relatedOperations"].as_array() {
                for op in rel {
                    let id = op.as_str().unwrap_or("");
                    if !seen_assigned.contains(id) {
                        return Err(AcademyError::new(
                            "academy_contract",
                            format!("Missing Academy operation for exception: {id}"),
                        ));
                    }
                }
            }
        }
    }

    Ok(json!({
        "openapi": "/api/openapi.json",
        "apiVersion": doc["info"]["version"],
        "installation": doc["x-portal-installation"],
        "workflows": workflows,
        "exceptions": exceptions,
    }))
}

/// Build the reference contract payload consumed by `luminovia-academy --browser-pack`/`--browser-index`.
pub fn build_catalogue(
    backend: &str,
    installation_id: Option<&str>,
    edition: &str,
    name: &str,
    release: Option<Value>,
) -> Result<Value, AcademyError> {
    let clean_backend = normalize_backend_url(backend)?;
    let api = academy_open_api(&clean_backend, installation_id, edition, name)?;
    let workflows = academy_workflow_index(&api)?;
    let mut out = json!({
        "api": api,
        "workflows": workflows,
        "client_format": "academy-clients-v1",
    });
    if let Some(rel) = release {
        out["release"] = rel;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_openapi_and_workflow_index() {
        let id = "c23c5015-398f-4d6a-9dd2-f7bb1d8b27ca";
        let cat = build_catalogue(
            "https://academy.example.invalid/backend/",
            Some(id),
            "customer-managed",
            "Example Academy",
            None,
        )
        .unwrap();
        let api = &cat["api"];
        assert_eq!(api["info"]["title"], "Example Academy API");
        assert_eq!(
            api["servers"],
            json!([{ "url": "https://academy.example.invalid/backend" }])
        );
        assert_eq!(
            api["x-portal-installation"],
            json!({
                "installation_id": id,
                "edition": "customer-managed",
                "customer_ready": false,
            })
        );
        assert_eq!(cat["client_format"], "academy-clients-v1");
        let wf = &cat["workflows"];
        assert_eq!(wf["openapi"], "/api/openapi.json");
        assert_eq!(wf["installation"], api["x-portal-installation"]);
        assert!(wf["workflows"].as_array().unwrap().len() >= 15);
    }

    #[test]
    fn rejects_non_https_or_credential_backend_urls() {
        assert!(normalize_backend_url("http://academy.example.com").is_err());
        assert!(normalize_backend_url("https://user:pass@academy.example.com").is_err());
        assert!(normalize_backend_url("https://academy.example.com?a=1").is_err());
        assert!(normalize_backend_url("http://127.0.0.1:54321/").is_ok());
    }
}
