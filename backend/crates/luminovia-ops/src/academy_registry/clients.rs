//! Generate the two downloadable SDKs from the actual OpenAPI wire order.
//! Signed historical packages depend on the exact order of fields and methods.
use super::{client_path, client_templates, ordered::Ordered};
use serde::{Deserialize, Serialize, de::IgnoredAny};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    io::{self, Read},
};

const MAX: usize = 16 * 1024 * 1024;
const INVALID: &str = "Unsupported or duplicate Academy client operation.";
const MISMATCH: &str = "Customer API client differs from its packaged contract.";
type Keys = Ordered<IgnoredAny>;

#[derive(Deserialize)]
struct Document {
    #[serde(rename = "x-portal-installation", default)]
    installation: Value,
    servers: Vec<Value>,
    info: Value,
    paths: Ordered<Methods>,
}
#[derive(Deserialize)]
struct Methods {
    get: Option<Input>,
    post: Option<Input>,
    put: Option<Input>,
    patch: Option<Input>,
    delete: Option<Input>,
    head: Option<Input>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Input {
    operation_id: String,
    security: Vec<Keys>,
    parameters: Option<Vec<Value>>,
    request_body: Option<Body>,
    deprecated: Option<bool>,
    responses: Option<Keys>,
}
#[derive(Default, Deserialize)]
struct Body {
    content: Option<Keys>,
    required: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Identity<'a> {
    edition: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    installation_id: Option<&'a Value>,
    open_api_version: &'a str,
    base_url: &'a str,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Operation<'a> {
    method: &'static str,
    path: &'a str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    path_parameters: Vec<String>,
    credentials: Vec<String>,
    query: Vec<String>,
    required_query: Vec<String>,
    origin_header: bool,
    content: Vec<String>,
    required_body: bool,
    deprecated: bool,
    statuses: Vec<String>,
}

fn keys(map: Option<Keys>) -> Vec<String> {
    map.into_iter()
        .flat_map(|m| m.0)
        .map(|(name, _)| name)
        .collect()
}
fn origin(url: &str) -> bool {
    if url == "/" {
        return true;
    }
    reqwest::Url::parse(url).is_ok_and(|parsed| {
        (parsed.scheme() == "https"
            || (parsed.scheme() == "http"
                && matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.query().unwrap_or_default().is_empty()
            && parsed.fragment().unwrap_or_default().is_empty()
    })
}

fn operation<'a>(
    method: &'static str,
    path: &'a str,
    placeholders: &[String],
    input: Input,
) -> Option<Operation<'a>> {
    if input.security.len() > 1 {
        return None;
    }
    let credentials = keys(input.security.into_iter().next());
    let body = input.request_body.unwrap_or_default();
    let content = keys(body.content);
    if credentials
        .iter()
        .any(|k| !matches!(k.as_str(), "apiKey" | "bearerAuth" | "integrationKey"))
        || content.iter().any(|k| {
            !matches!(
                k.as_str(),
                "application/json" | "image/png" | "multipart/form-data"
            )
        })
    {
        return None;
    }
    let mut query = Vec::new();
    let mut required_query = Vec::new();
    let mut origin_header = false;
    let mut missing: HashSet<_> = placeholders.iter().map(String::as_str).collect();
    for parameter in input.parameters.unwrap_or_default() {
        let name = parameter["name"].as_str()?;
        match parameter["in"].as_str()? {
            "query" => {
                query.push(name.to_owned());
                if parameter["required"] == true {
                    required_query.push(name.to_owned());
                }
            }
            "header" if name == "Origin" => origin_header = true,
            "path"
                if parameter["required"] == true
                    && parameter["schema"]["type"] == "string"
                    && parameter["schema"]["format"] == "uuid"
                    && missing.remove(name) => {}
            _ => return None,
        }
    }
    if !missing.is_empty() {
        return None;
    }
    Some(Operation {
        method,
        path,
        path_parameters: placeholders.to_vec(),
        credentials,
        query,
        required_query,
        origin_header,
        content,
        required_body: body.required == Some(true),
        deprecated: input.deprecated == Some(true),
        statuses: keys(input.responses),
    })
}

fn generate(bytes: &[u8]) -> Result<[String; 2], &'static str> {
    if bytes.len() > MAX {
        return Err(INVALID);
    }
    let mut doc: Document =
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map_err(|_| INVALID)?;
    let installation = doc.installation;
    let edition = installation["edition"]
        .as_str()
        .filter(|v| matches!(*v, "customer-managed" | "customer-self-hosted"))
        .ok_or("Only a dedicated Academy contract may generate these clients.")?;
    let base_url = doc
        .servers
        .first()
        .and_then(|s| s["url"].as_str())
        .filter(|v| origin(v))
        .ok_or("Invalid Academy client API origin.")?;
    let identity = Identity {
        edition,
        installation_id: installation.get("installation_id"),
        open_api_version: doc.info["version"].as_str().ok_or(INVALID)?,
        base_url,
    };
    let mut operations = Ordered(Vec::new());
    let mut seen = HashSet::new();
    let mut paths = false;
    for (path, methods) in &mut doc.paths.0 {
        let names =
            client_path::parameters(path).ok_or("Unsupported Academy client operation path.")?;
        for (method, input) in [
            ("GET", methods.get.take()),
            ("POST", methods.post.take()),
            ("PUT", methods.put.take()),
            ("PATCH", methods.patch.take()),
            ("DELETE", methods.delete.take()),
            ("HEAD", methods.head.take()),
        ] {
            let Some(mut input) = input else { continue };
            let id = std::mem::take(&mut input.operation_id);
            if id.is_empty() || !seen.insert(id.clone()) {
                return Err(INVALID);
            }
            paths |= !names.is_empty();
            operations
                .0
                .push((id, operation(method, path, &names, input).ok_or(INVALID)?));
        }
    }
    operations.sort_keys();
    client_templates::render(&identity, &operations, paths)
        .filter(|pair| pair.iter().all(|s| s.len() <= MAX))
        .ok_or(INVALID)
}

pub(super) fn validate(files: &BTreeMap<&str, &[u8]>, required: bool) -> Result<(), &'static str> {
    match (files.get("api/client.ts"), files.get("api/client.py")) {
        (None, None) if !required => Ok(()),
        (Some(ts), Some(py)) => {
            let [expected_ts, expected_py] =
                generate(files.get("api/openapi.json").ok_or(MISMATCH)?)?;
            if *ts == expected_ts.as_bytes() && *py == expected_py.as_bytes() {
                Ok(())
            } else {
                Err(MISMATCH)
            }
        }
        _ => Err(MISMATCH),
    }
}
pub(crate) fn run() -> Result<(), &'static str> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    serde_json::to_writer(io::stdout().lock(), &generate(&bytes)?).map_err(|_| INVALID)
}
