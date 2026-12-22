//! OpenAPI & Zod JSON Schema contract validator mirroring
//! `scripts/testing/openapi-contract.mjs` and
//! `scripts/testing/premium-lms-contract.mjs`.
//!
//! Embeds compiled contract snapshots via `include_str!` and validates JSON
//! values against Draft 2020-12 / OpenAPI 3.1 schemas in pure Rust without
//! external schema-crate dependencies.

use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::is_uuid_any_case;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::OnceLock;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::api::SupabaseClient;
use super::util::QaError;

const PORTAL_OPENAPI_JSON: &str = include_str!("../../src/contracts/portal-openapi.generated.json");
const ACADEMY_OPENAPI_JSON: &str =
    include_str!("../../src/contracts/academy-openapi.generated.json");
const ACCOUNTS_OPENAPI_JSON: &str = include_str!("../../src/contracts/accounts.json");
const ZOD_SCHEMAS_JSON: &str = include_str!("../../src/contracts/zod-schemas.generated.json");

static PORTAL_VALIDATOR: OnceLock<ContractValidator> = OnceLock::new();
static ACADEMY_VALIDATOR: OnceLock<ContractValidator> = OnceLock::new();
static ACCOUNTS_VALIDATOR: OnceLock<ContractValidator> = OnceLock::new();
static ZOD_VALIDATOR: OnceLock<ContractValidator> = OnceLock::new();

/// Embedded OpenAPI / Zod schema validator.
pub struct ContractValidator {
    doc: Value,
}

impl ContractValidator {
    /// Returns the shared internal Portal OpenAPI validator.
    pub fn portal() -> &'static Self {
        PORTAL_VALIDATOR.get_or_init(|| {
            let doc: Value = serde_json::from_str(PORTAL_OPENAPI_JSON)
                .expect("embedded portal-openapi.generated.json must parse");
            Self { doc }
        })
    }

    /// Returns the shared dedicated Academy OpenAPI validator.
    pub fn academy() -> &'static Self {
        ACADEMY_VALIDATOR.get_or_init(|| {
            let doc: Value = serde_json::from_str(ACADEMY_OPENAPI_JSON)
                .expect("embedded academy-openapi.generated.json must parse");
            Self { doc }
        })
    }

    /// Returns the shared Account API OpenAPI validator (`accounts.json`).
    pub fn accounts() -> &'static Self {
        ACCOUNTS_VALIDATOR.get_or_init(|| {
            let doc: Value = serde_json::from_str(ACCOUNTS_OPENAPI_JSON)
                .expect("embedded accounts.json must parse");
            Self { doc }
        })
    }

    /// Returns the shared Zod JSON Schema snapshot validator (`zod-schemas.generated.json`).
    pub fn zod() -> &'static Self {
        ZOD_VALIDATOR.get_or_init(|| {
            let doc: Value = serde_json::from_str(ZOD_SCHEMAS_JSON)
                .expect("embedded zod-schemas.generated.json must parse");
            Self { doc }
        })
    }

    /// Creates a validator from an arbitrary OpenAPI or schema bundle JSON document.
    pub fn from_value(doc: Value) -> Self {
        Self { doc }
    }

    pub fn document(&self) -> &Value {
        &self.doc
    }

    pub fn paths(&self) -> Result<&Map<String, Value>, QaError> {
        self.doc
            .get("paths")
            .and_then(Value::as_object)
            .ok_or_else(|| QaError::new("OpenAPI document missing paths object"))
    }

    pub fn operation(&self, path: &str, method: &str) -> Result<&Value, QaError> {
        let lower = method.to_ascii_lowercase();
        self.paths()?
            .get(path)
            .and_then(|p| p.get(&lower))
            .ok_or_else(|| QaError::new(format!("Missing OpenAPI operation {method} {path}")))
    }

    pub fn request_schema(&self, path: &str, method: &str) -> Result<&Value, QaError> {
        self.operation(path, method)?
            .get("requestBody")
            .and_then(|rb| rb.get("content"))
            .and_then(|c| c.get("application/json"))
            .and_then(|j| j.get("schema"))
            .ok_or_else(|| {
                QaError::new(format!(
                    "Missing JSON requestBody schema for {method} {path}"
                ))
            })
    }

    pub fn response_entry(&self, path: &str, method: &str, status: u16) -> Result<&Value, QaError> {
        let code = status.to_string();
        self.operation(path, method)?
            .get("responses")
            .and_then(|r| r.get(&code))
            .ok_or_else(|| {
                QaError::new(format!(
                    "Missing OpenAPI response {status} for {method} {path}"
                ))
            })
    }

    pub fn response_schema(
        &self,
        path: &str,
        method: &str,
        status: u16,
    ) -> Result<&Value, QaError> {
        self.response_entry(path, method, status)?
            .get("content")
            .and_then(|c| c.get("application/json"))
            .and_then(|j| j.get("schema"))
            .ok_or_else(|| {
                QaError::new(format!(
                    "Missing application/json schema for {method} {path} status {status}"
                ))
            })
    }

    pub fn has_empty_response(&self, path: &str, method: &str, status: u16) -> bool {
        self.response_entry(path, method, status)
            .map(|entry| entry.get("content").is_none())
            .unwrap_or(false)
    }

    pub fn rpc_request_schema(&self, name: &str) -> Result<&Value, QaError> {
        self.request_schema(&format!("/rest/v1/rpc/{name}"), "post")
    }

    pub fn rpc_response_schema(&self, name: &str, status: u16) -> Result<&Value, QaError> {
        self.response_schema(&format!("/rest/v1/rpc/{name}"), "post", status)
    }

    /// Validates `body` against the `POST /rest/v1/rpc/{name}` request schema.
    pub fn validate_rpc_request(&self, name: &str, body: &Value) -> Result<(), QaError> {
        let schema = self.rpc_request_schema(name)?;
        validate_with_roots(schema, schema, &self.doc, body, "$")
    }

    /// Validates `payload` against the `POST /rest/v1/rpc/{name}` response schema.
    pub fn validate_rpc_response(
        &self,
        name: &str,
        status: u16,
        payload: &Value,
    ) -> Result<(), QaError> {
        let schema = self.rpc_response_schema(name, status)?;
        validate_with_roots(schema, schema, &self.doc, payload, "$")
    }

    /// Validates `body` against the request schema of `method path`.
    pub fn validate_path_request(
        &self,
        path: &str,
        method: &str,
        body: &Value,
    ) -> Result<(), QaError> {
        let schema = self.request_schema(path, method)?;
        validate_with_roots(schema, schema, &self.doc, body, "$")
    }

    /// Validates `payload` against the response schema of `method path` at `status`.
    pub fn validate_path_response(
        &self,
        path: &str,
        method: &str,
        status: u16,
        payload: &Value,
    ) -> Result<(), QaError> {
        let schema = self.response_schema(path, method, status)?;
        validate_with_roots(schema, schema, &self.doc, payload, "$")
    }

    /// Validates `payload` against a named schema exported in `zod-schemas.generated.json`.
    pub fn validate_zod(&self, schema_name: &str, payload: &Value) -> Result<(), QaError> {
        let schema = self.doc.get(schema_name).ok_or_else(|| {
            QaError::new(format!(
                "Unknown Zod schema snapshot '{schema_name}' in zod-schemas.generated.json"
            ))
        })?;
        validate_with_roots(schema, schema, &self.doc, payload, "$")
    }

    /// Validates `payload` against an explicit JSON Schema value with this
    /// document as fallback `$ref` root.
    pub fn validate_against(&self, schema: &Value, payload: &Value) -> Result<(), QaError> {
        validate_with_roots(schema, schema, &self.doc, payload, "$")
    }
}

/// Validates a JSON value against a standalone JSON Schema value.
pub fn validate_schema(schema: &Value, value: &Value) -> Result<(), QaError> {
    validate_with_roots(schema, schema, schema, value, "$")
}

/// Validates a PostgREST RPC request payload against `portalOpenApi`,
/// mirroring `rpcRequest` in `scripts/testing/openapi-contract.mjs`.
pub fn rpc_request(name: &str, body: &Value) -> Result<(), QaError> {
    ContractValidator::portal().validate_rpc_request(name, body)
}

/// Validates a PostgREST RPC response payload against `portalOpenApi`,
/// mirroring `rpcResponse` in `scripts/testing/openapi-contract.mjs`.
pub fn rpc_response(name: &str, status: u16, payload: &Value) -> Result<(), QaError> {
    ContractValidator::portal().validate_rpc_response(name, status, payload)
}

/// Validates a 200 RPC response against `portalOpenApi`, mirroring
/// `assertLmsResponse` in `scripts/testing/premium-lms-contract.mjs`.
pub fn assert_lms_response(name: &str, response: &Value) -> Result<(), QaError> {
    rpc_response(name, 200, response)
}

/// Validates parsed JSON from an internal Edge or RPC POST operation, mirroring
/// `portalJsonResponse` in `scripts/testing/openapi-contract.mjs`.
pub fn portal_json_response(path: &str, status: u16, payload: &Value) -> Result<(), QaError> {
    ContractValidator::portal().validate_path_response(path, "post", status, payload)
}

/// Validates an Account API response against `accounts.json`, mirroring
/// `accountResponse` in `scripts/testing/openapi-contract.mjs`.
pub fn account_response(
    path: &str,
    method: &str,
    status: u16,
    payload: &Value,
) -> Result<(), QaError> {
    ContractValidator::accounts().validate_path_response(path, method, status, payload)
}

/// Confirms the Account API contract against HTTP success bodies, mirroring
/// `verifyAccountHttpResponse` in `scripts/testing/openapi-contract.mjs`.
pub fn verify_account_http_response(
    relative_path: &str,
    method: &str,
    status: u16,
    payload: &Value,
) -> Result<(), QaError> {
    if !(200..300).contains(&status) || status == 204 {
        return Ok(());
    }
    let clean = relative_path.split('?').next().unwrap_or("");
    let route = format!("/v1/{}", clean.trim_start_matches('/'));
    let accounts = ContractValidator::accounts();
    let template = accounts
        .paths()?
        .keys()
        .find(|tmpl| match_path_template(tmpl, &route))
        .cloned()
        .ok_or_else(|| QaError::new(format!("Missing account contract for {method} {route}")))?;
    accounts.validate_path_response(&template, method, status, payload)
}

fn match_path_template(template: &str, actual: &str) -> bool {
    let t_segs: Vec<&str> = template.split('/').collect();
    let a_segs: Vec<&str> = actual.split('/').collect();
    if t_segs.len() != a_segs.len() {
        return false;
    }
    t_segs
        .iter()
        .zip(a_segs.iter())
        .all(|(t, a)| (t.starts_with('{') && t.ends_with('}') && !a.is_empty()) || t == a)
}

/// Validates `payload` against a named Zod schema snapshot in `zod-schemas.generated.json`.
pub fn assert_zod_schema(schema_name: &str, payload: &Value) -> Result<(), QaError> {
    ContractValidator::zod().validate_zod(schema_name, payload)
}

/// Exercises the actual REST endpoint and validates its request and documented
/// success or error body, mirroring `documentedRpc` in
/// `scripts/testing/openapi-contract.mjs`.
pub async fn documented_rpc(
    client: &SupabaseClient,
    name: &str,
    args: Value,
    expected_status: u16,
    expected_error_code: Option<&str>,
) -> Result<Value, QaError> {
    let portal = ContractValidator::portal();
    if expected_status == 200 || expected_status == 204 {
        portal.validate_rpc_request(name, &args)?;
    }
    let result = client.rpc(name, args).await?;
    if result.status != expected_status {
        let code = result.error_code().unwrap_or("success");
        return Err(QaError::http(
            result.status,
            result.error_code().map(str::to_owned),
            format!(
                "{name}: expected status {expected_status}, got {} ({code})",
                result.status
            ),
        ));
    }
    if expected_status == 200 {
        if let Some(err) = result.error {
            return Err(QaError::http(
                result.status,
                err.code,
                format!("{name}: unexpected error {}", err.message),
            ));
        }
        let data = result.data.unwrap_or(Value::Null);
        portal.validate_rpc_response(name, 200, &data)?;
        return Ok(data);
    }
    if expected_status == 204 {
        if let Some(err) = result.error {
            return Err(QaError::http(
                result.status,
                err.code,
                format!("{name}: unexpected error {}", err.message),
            ));
        }
        if result.data.as_ref().is_some_and(|v| !v.is_null()) {
            return Err(QaError::new(format!(
                "{name}: expected null data for 204 response"
            )));
        }
        if !portal.has_empty_response(&format!("/rest/v1/rpc/{name}"), "post", 204) {
            return Err(QaError::new(format!(
                "{name}: expected a documented empty 204 response"
            )));
        }
        return Ok(Value::Null);
    }
    let err = result.error.ok_or_else(|| {
        QaError::new(format!(
            "{name}: expected error response with status {expected_status}"
        ))
    })?;
    if let Some(expected_code) = expected_error_code
        && err.code.as_deref() != Some(expected_code)
    {
        return Err(QaError::http(
            expected_status,
            err.code.clone(),
            format!(
                "{name}: expected error code {expected_code}, got {:?}",
                err.code
            ),
        ));
    }
    let err_json = serde_json::to_value(&err)?;
    portal.validate_rpc_response(name, expected_status, &err_json)?;
    Ok(Value::Null)
}

// ---------------------------------------------------------------------------
// Draft 2020-12 / OpenAPI 3.1 JSON Schema Validator
// ---------------------------------------------------------------------------

const MAX_SCHEMA_DEPTH: usize = 64;

fn resolve_json_pointer<'a>(root: &'a Value, pointer: &str) -> Option<&'a Value> {
    if pointer == "#" {
        return Some(root);
    }
    let rest = pointer.strip_prefix("#/")?;
    let mut cur = root;
    for raw_seg in rest.split('/') {
        let seg = raw_seg.replace("~1", "/").replace("~0", "~");
        cur = match cur {
            Value::Object(map) => map.get(&seg)?,
            Value::Array(arr) => arr.get(seg.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

fn validate_with_roots(
    schema: &Value,
    schema_root: &Value,
    doc_root: &Value,
    value: &Value,
    path: &str,
) -> Result<(), QaError> {
    validate_inner(schema, schema_root, doc_root, value, path, 0)
}

fn validate_inner(
    schema: &Value,
    schema_root: &Value,
    doc_root: &Value,
    value: &Value,
    path: &str,
    depth: usize,
) -> Result<(), QaError> {
    if depth > MAX_SCHEMA_DEPTH {
        return Err(QaError::new(format!(
            "{path}: schema recursion depth exceeded"
        )));
    }
    match schema {
        Value::Bool(true) => return Ok(()),
        Value::Bool(false) => {
            return Err(QaError::new(format!("{path}: rejected by false schema")));
        }
        Value::Object(_) => {}
        _ => return Err(QaError::new(format!("{path}: invalid schema node"))),
    }
    let obj = schema.as_object().expect("checked object");

    if let Some(ref_str) = obj.get("$ref").and_then(Value::as_str) {
        let target = resolve_json_pointer(schema_root, ref_str)
            .or_else(|| resolve_json_pointer(doc_root, ref_str))
            .ok_or_else(|| QaError::new(format!("{path}: unresolved $ref {ref_str}")))?;
        validate_inner(target, schema_root, doc_root, value, path, depth + 1)?;
    }

    if let Some(expected_const) = obj.get("const")
        && !json_eq(value, expected_const)
    {
        return Err(QaError::new(format!(
            "{path}: expected const {expected_const}, got {value}"
        )));
    }

    if let Some(enum_vals) = obj.get("enum").and_then(Value::as_array)
        && !enum_vals.iter().any(|item| json_eq(value, item))
    {
        return Err(QaError::new(format!("{path}: value {value} not in enum")));
    }

    let nullable = obj
        .get("nullable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Some(type_val) = obj.get("type")
        && !(nullable && value.is_null())
    {
        let matches = match type_val {
            Value::String(t) => matches_type(value, t),
            Value::Array(ts) => ts
                .iter()
                .filter_map(Value::as_str)
                .any(|t| matches_type(value, t)),
            _ => true,
        };
        if !matches {
            return Err(QaError::new(format!(
                "{path}: expected type {type_val}, got {value}"
            )));
        }
    }

    if let Some(all_of) = obj.get("allOf").and_then(Value::as_array) {
        for sub in all_of {
            validate_inner(sub, schema_root, doc_root, value, path, depth + 1)?;
        }
    }
    if let Some(any_of) = obj.get("anyOf").and_then(Value::as_array) {
        let mut last_err = None;
        let mut matched = false;
        for sub in any_of {
            match validate_inner(sub, schema_root, doc_root, value, path, depth + 1) {
                Ok(()) => {
                    matched = true;
                    break;
                }
                Err(err) => last_err = Some(err),
            }
        }
        if !matched {
            return Err(
                last_err.unwrap_or_else(|| QaError::new(format!("{path}: did not match anyOf")))
            );
        }
    }
    if let Some(one_of) = obj.get("oneOf").and_then(Value::as_array) {
        let mut count = 0_usize;
        let mut last_err = None;
        for sub in one_of {
            match validate_inner(sub, schema_root, doc_root, value, path, depth + 1) {
                Ok(()) => count += 1,
                Err(err) => last_err = Some(err),
            }
        }
        if count != 1 {
            return Err(QaError::new(format!(
                "{path}: expected exactly 1 oneOf match, got {count} ({})",
                last_err.map(|e| e.message).unwrap_or_default()
            )));
        }
    }
    if let Some(not_schema) = obj.get("not")
        && validate_inner(not_schema, schema_root, doc_root, value, path, depth + 1).is_ok()
    {
        return Err(QaError::new(format!(
            "{path}: matched disallowed 'not' schema"
        )));
    }

    if let Some(if_schema) = obj.get("if") {
        if validate_inner(if_schema, schema_root, doc_root, value, path, depth + 1).is_ok() {
            if let Some(then_schema) = obj.get("then") {
                validate_inner(then_schema, schema_root, doc_root, value, path, depth + 1)?;
            }
        } else if let Some(else_schema) = obj.get("else") {
            validate_inner(else_schema, schema_root, doc_root, value, path, depth + 1)?;
        }
    }

    match value {
        Value::String(s) => validate_string(obj, s, path)?,
        Value::Number(n) => validate_number(obj, n, path)?,
        Value::Array(arr) => validate_array(obj, schema_root, doc_root, arr, path, depth)?,
        Value::Object(map) => validate_object(obj, schema_root, doc_root, map, path, depth)?,
        _ => {}
    }

    Ok(())
}

fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if na == nb {
                return true;
            }
            match (na.as_f64(), nb.as_f64()) {
                (Some(fa), Some(fb)) => fa == fb,
                _ => false,
            }
        }
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_eq(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_eq(v, vb)))
        }
        _ => a == b,
    }
}

fn is_json_integer(n: &serde_json::Number) -> bool {
    n.is_i64()
        || n.is_u64()
        || n.as_f64()
            .is_some_and(|f| f.is_finite() && f.fract() == 0.0)
}

fn matches_type(value: &Value, ty: &str) -> bool {
    match ty {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.as_number().is_some_and(is_json_integer),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => true,
    }
}

fn validate_string(obj: &Map<String, Value>, s: &str, path: &str) -> Result<(), QaError> {
    let char_len = s.chars().count();
    if let Some(min_len) = obj.get("minLength").and_then(Value::as_u64)
        && (char_len as u64) < min_len
    {
        return Err(QaError::new(format!(
            "{path}: string length {char_len} < minLength {min_len}"
        )));
    }
    if let Some(max_len) = obj.get("maxLength").and_then(Value::as_u64)
        && (char_len as u64) > max_len
    {
        return Err(QaError::new(format!(
            "{path}: string length {char_len} > maxLength {max_len}"
        )));
    }
    if let Some(pattern) = obj.get("pattern").and_then(Value::as_str)
        && !ecma_regex_matches(pattern, s)?
    {
        return Err(QaError::new(format!(
            "{path}: string {s:?} failed pattern /{pattern}/"
        )));
    }
    if let Some(format) = obj.get("format").and_then(Value::as_str)
        && !matches_format(format, s)
    {
        return Err(QaError::new(format!(
            "{path}: string {s:?} failed format '{format}'"
        )));
    }
    Ok(())
}

fn matches_format(format: &str, s: &str) -> bool {
    match format {
        "uuid" => is_uuid_any_case(s),
        "date-time" => OffsetDateTime::parse(s, &Rfc3339).is_ok(),
        "date" => s.len() == 10 && jiff::civil::Date::from_str(s).is_ok(),
        "email" => {
            let Some((local, domain)) = s.split_once('@') else {
                return false;
            };
            !local.is_empty()
                && !domain.is_empty()
                && !domain.contains('@')
                && domain.contains('.')
                && !s.chars().any(char::is_whitespace)
        }
        "uri" => {
            let Some((scheme, rest)) = s.split_once(':') else {
                return false;
            };
            !scheme.is_empty()
                && !rest.is_empty()
                && scheme.bytes().enumerate().all(|(i, b)| {
                    if i == 0 {
                        b.is_ascii_alphabetic()
                    } else {
                        b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')
                    }
                })
                && !s.chars().any(char::is_whitespace)
        }
        "sha256_hex" => is_lower_hex(s, 64),
        _ => true,
    }
}

fn validate_number(
    obj: &Map<String, Value>,
    n: &serde_json::Number,
    path: &str,
) -> Result<(), QaError> {
    let val = n
        .as_f64()
        .ok_or_else(|| QaError::new(format!("{path}: non-finite number")))?;
    if let Some(min) = obj.get("minimum").and_then(Value::as_f64)
        && val < min
    {
        return Err(QaError::new(format!("{path}: {val} < minimum {min}")));
    }
    if let Some(max) = obj.get("maximum").and_then(Value::as_f64)
        && val > max
    {
        return Err(QaError::new(format!("{path}: {val} > maximum {max}")));
    }
    if let Some(excl_min) = obj.get("exclusiveMinimum") {
        if let Some(limit) = excl_min.as_f64() {
            if val <= limit {
                return Err(QaError::new(format!(
                    "{path}: {val} <= exclusiveMinimum {limit}"
                )));
            }
        } else if excl_min.as_bool() == Some(true)
            && let Some(min) = obj.get("minimum").and_then(Value::as_f64)
            && val <= min
        {
            return Err(QaError::new(format!(
                "{path}: {val} <= exclusive minimum {min}"
            )));
        }
    }
    if let Some(excl_max) = obj.get("exclusiveMaximum") {
        if let Some(limit) = excl_max.as_f64() {
            if val >= limit {
                return Err(QaError::new(format!(
                    "{path}: {val} >= exclusiveMaximum {limit}"
                )));
            }
        } else if excl_max.as_bool() == Some(true)
            && let Some(max) = obj.get("maximum").and_then(Value::as_f64)
            && val >= max
        {
            return Err(QaError::new(format!(
                "{path}: {val} >= exclusive maximum {max}"
            )));
        }
    }
    if let Some(mult) = obj.get("multipleOf").and_then(Value::as_f64)
        && mult > 0.0
    {
        let ratio = val / mult;
        if (ratio - ratio.round()).abs() > 1e-9 {
            return Err(QaError::new(format!(
                "{path}: {val} is not a multipleOf {mult}"
            )));
        }
    }
    Ok(())
}

fn validate_array(
    obj: &Map<String, Value>,
    schema_root: &Value,
    doc_root: &Value,
    arr: &[Value],
    path: &str,
    depth: usize,
) -> Result<(), QaError> {
    if let Some(min_items) = obj.get("minItems").and_then(Value::as_u64)
        && (arr.len() as u64) < min_items
    {
        return Err(QaError::new(format!(
            "{path}: array length {} < minItems {min_items}",
            arr.len()
        )));
    }
    if let Some(max_items) = obj.get("maxItems").and_then(Value::as_u64)
        && (arr.len() as u64) > max_items
    {
        return Err(QaError::new(format!(
            "{path}: array length {} > maxItems {max_items}",
            arr.len()
        )));
    }
    if obj.get("uniqueItems").and_then(Value::as_bool) == Some(true) {
        for (i, left) in arr.iter().enumerate() {
            if arr[i + 1..].iter().any(|right| json_eq(left, right)) {
                return Err(QaError::new(format!("{path}: duplicate array items")));
            }
        }
    }
    let prefix_len = if let Some(prefix) = obj.get("prefixItems").and_then(Value::as_array) {
        for (idx, (item, item_schema)) in arr.iter().zip(prefix.iter()).enumerate() {
            validate_inner(
                item_schema,
                schema_root,
                doc_root,
                item,
                &format!("{path}[{idx}]"),
                depth + 1,
            )?;
        }
        prefix.len()
    } else {
        0
    };
    if let Some(items_schema) = obj.get("items") {
        match items_schema {
            Value::Array(tuple_schemas) => {
                for (idx, (item, item_schema)) in arr.iter().zip(tuple_schemas.iter()).enumerate() {
                    validate_inner(
                        item_schema,
                        schema_root,
                        doc_root,
                        item,
                        &format!("{path}[{idx}]"),
                        depth + 1,
                    )?;
                }
            }
            _ => {
                for (idx, item) in arr.iter().enumerate().skip(prefix_len) {
                    validate_inner(
                        items_schema,
                        schema_root,
                        doc_root,
                        item,
                        &format!("{path}[{idx}]"),
                        depth + 1,
                    )?;
                }
            }
        }
    }
    if let Some(contains_schema) = obj.get("contains") {
        let matches = arr
            .iter()
            .filter(|item| {
                validate_inner(
                    contains_schema,
                    schema_root,
                    doc_root,
                    item,
                    path,
                    depth + 1,
                )
                .is_ok()
            })
            .count() as u64;
        let min_c = obj.get("minContains").and_then(Value::as_u64).unwrap_or(1);
        if matches < min_c {
            return Err(QaError::new(format!(
                "{path}: contains matched {matches} < {min_c}"
            )));
        }
        if let Some(max_c) = obj.get("maxContains").and_then(Value::as_u64)
            && matches > max_c
        {
            return Err(QaError::new(format!(
                "{path}: contains matched {matches} > {max_c}"
            )));
        }
    }
    Ok(())
}

fn validate_object(
    obj: &Map<String, Value>,
    schema_root: &Value,
    doc_root: &Value,
    map: &Map<String, Value>,
    path: &str,
    depth: usize,
) -> Result<(), QaError> {
    if let Some(min_props) = obj.get("minProperties").and_then(Value::as_u64)
        && (map.len() as u64) < min_props
    {
        return Err(QaError::new(format!(
            "{path}: object properties {} < minProperties {min_props}",
            map.len()
        )));
    }
    if let Some(max_props) = obj.get("maxProperties").and_then(Value::as_u64)
        && (map.len() as u64) > max_props
    {
        return Err(QaError::new(format!(
            "{path}: object properties {} > maxProperties {max_props}",
            map.len()
        )));
    }
    if let Some(required) = obj.get("required").and_then(Value::as_array) {
        for req in required.iter().filter_map(Value::as_str) {
            if !map.contains_key(req) {
                return Err(QaError::new(format!(
                    "{path}: missing required property '{req}'"
                )));
            }
        }
    }
    if let Some(dep_req) = obj.get("dependentRequired").and_then(Value::as_object) {
        for (key, reqs) in dep_req {
            if map.contains_key(key)
                && let Some(arr) = reqs.as_array()
            {
                for req in arr.iter().filter_map(Value::as_str) {
                    if !map.contains_key(req) {
                        return Err(QaError::new(format!(
                            "{path}: missing dependentRequired property '{req}' for '{key}'"
                        )));
                    }
                }
            }
        }
    }
    if let Some(dep_schemas) = obj.get("dependentSchemas").and_then(Value::as_object) {
        for (key, subschema) in dep_schemas {
            if map.contains_key(key) {
                validate_inner(
                    subschema,
                    schema_root,
                    doc_root,
                    &Value::Object(map.clone()),
                    path,
                    depth + 1,
                )?;
            }
        }
    }
    if let Some(prop_names_schema) = obj.get("propertyNames") {
        for key in map.keys() {
            validate_inner(
                prop_names_schema,
                schema_root,
                doc_root,
                &Value::String(key.clone()),
                &format!("{path}.<key:{key}>"),
                depth + 1,
            )?;
        }
    }

    let properties = obj.get("properties").and_then(Value::as_object);
    let pattern_properties = obj.get("patternProperties").and_then(Value::as_object);
    let additional = obj.get("additionalProperties");

    for (key, val) in map {
        let mut matched_known = false;
        let child_path = format!("{path}.{key}");
        if let Some(props) = properties
            && let Some(prop_schema) = props.get(key)
        {
            matched_known = true;
            validate_inner(
                prop_schema,
                schema_root,
                doc_root,
                val,
                &child_path,
                depth + 1,
            )?;
        }
        if let Some(pat_props) = pattern_properties {
            for (pat, prop_schema) in pat_props {
                if ecma_regex_matches(pat, key)? {
                    matched_known = true;
                    validate_inner(
                        prop_schema,
                        schema_root,
                        doc_root,
                        val,
                        &child_path,
                        depth + 1,
                    )?;
                }
            }
        }
        if !matched_known && let Some(add_schema) = additional {
            match add_schema {
                Value::Bool(false) => {
                    return Err(QaError::new(format!(
                        "{path}: unexpected additional property '{key}'"
                    )));
                }
                Value::Bool(true) => {}
                _ => {
                    validate_inner(
                        add_schema,
                        schema_root,
                        doc_root,
                        val,
                        &child_path,
                        depth + 1,
                    )?;
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Minimal ECMA-262 compatible regex parser & backtracking matcher
// Supports: ^, $, ., literals, escapes (\d,\w,\s,\p{Cc},\xHH,\uHHHH), [...],
// [^...], (?:...), (...), (?=...), (?!...), |, *, +, ?, {n,m}, lazy *?/+?/??
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum ClassItem {
    Single(char),
    Range(char, char),
    Digit,
    NonDigit,
    Word,
    NonWord,
    Space,
    NonSpace,
    UnicodeCc,
}

impl ClassItem {
    fn matches(&self, ch: char) -> bool {
        match *self {
            Self::Single(c) => ch == c,
            Self::Range(a, b) => (a..=b).contains(&ch),
            Self::Digit => ch.is_ascii_digit(),
            Self::NonDigit => !ch.is_ascii_digit(),
            Self::Word => ch.is_ascii_alphanumeric() || ch == '_',
            Self::NonWord => !(ch.is_ascii_alphanumeric() || ch == '_'),
            Self::Space => ch.is_whitespace(),
            Self::NonSpace => !ch.is_whitespace(),
            Self::UnicodeCc => ch.is_control(),
        }
    }
}

#[derive(Clone, Debug)]
enum RegexNode {
    Seq(Vec<RegexNode>),
    Alt(Vec<RegexNode>),
    Quant {
        inner: Box<RegexNode>,
        min: usize,
        max: Option<usize>,
        lazy: bool,
    },
    AnchorStart,
    AnchorEnd,
    WordBoundary {
        negated: bool,
    },
    AnyChar,
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
    Lookahead {
        positive: bool,
        inner: Box<RegexNode>,
    },
}

struct RegexParser {
    chars: Vec<char>,
    pos: usize,
}

impl RegexParser {
    fn new(pattern: &str) -> Self {
        Self {
            chars: pattern.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += 1;
        Some(ch)
    }

    fn parse(&mut self) -> Result<RegexNode, QaError> {
        let node = self.parse_alt()?;
        if self.pos != self.chars.len() {
            return Err(QaError::new("Unexpected trailing regex character"));
        }
        Ok(node)
    }

    fn parse_alt(&mut self) -> Result<RegexNode, QaError> {
        let mut branches = vec![self.parse_seq()?];
        while self.peek() == Some('|') {
            self.pos += 1;
            branches.push(self.parse_seq()?);
        }
        if branches.len() == 1 {
            Ok(branches.into_iter().next().expect("1 branch"))
        } else {
            Ok(RegexNode::Alt(branches))
        }
    }

    fn parse_seq(&mut self) -> Result<RegexNode, QaError> {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if matches!(ch, '|' | ')') {
                break;
            }
            let atom = self.parse_atom()?;
            let quant = self.parse_quantifier(atom)?;
            items.push(quant);
        }
        if items.len() == 1 {
            Ok(items.into_iter().next().expect("1 item"))
        } else {
            Ok(RegexNode::Seq(items))
        }
    }

    fn parse_atom(&mut self) -> Result<RegexNode, QaError> {
        let ch = self
            .next()
            .ok_or_else(|| QaError::new("Unexpected end of regex"))?;
        match ch {
            '^' => Ok(RegexNode::AnchorStart),
            '$' => Ok(RegexNode::AnchorEnd),
            '.' => Ok(RegexNode::AnyChar),
            '[' => self.parse_class(),
            '(' => self.parse_group(),
            '\\' => {
                if matches!(self.peek(), Some('b' | 'B')) {
                    let esc = self.next().expect("checked peek");
                    Ok(RegexNode::WordBoundary {
                        negated: esc == 'B',
                    })
                } else {
                    let item = self.parse_escape_item()?;
                    Ok(RegexNode::Class {
                        negated: false,
                        items: vec![item],
                    })
                }
            }
            other => Ok(RegexNode::Class {
                negated: false,
                items: vec![ClassItem::Single(other)],
            }),
        }
    }

    fn parse_group(&mut self) -> Result<RegexNode, QaError> {
        let mut lookahead: Option<bool> = None;
        if self.peek() == Some('?') {
            self.pos += 1;
            match self.next() {
                Some(':') => {}
                Some('=') => lookahead = Some(true),
                Some('!') => lookahead = Some(false),
                _ => {
                    return Err(QaError::new("Unsupported regex group construct"));
                }
            }
        }
        let inner = self.parse_alt()?;
        if self.next() != Some(')') {
            return Err(QaError::new("Unclosed regex group"));
        }
        match lookahead {
            Some(positive) => Ok(RegexNode::Lookahead {
                positive,
                inner: Box::new(inner),
            }),
            None => Ok(inner),
        }
    }

    fn parse_class(&mut self) -> Result<RegexNode, QaError> {
        let negated = if self.peek() == Some('^') {
            self.pos += 1;
            true
        } else {
            false
        };
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == ']' {
                self.pos += 1;
                return Ok(RegexNode::Class { negated, items });
            }
            let first = self.parse_class_atom()?;
            if self.peek() == Some('-')
                && self.chars.get(self.pos + 1).copied() != Some(']')
                && let ClassItem::Single(start) = first
            {
                self.pos += 1; // consume '-'
                if let ClassItem::Single(end) = self.parse_class_atom()? {
                    items.push(ClassItem::Range(start, end));
                    continue;
                }
                items.push(ClassItem::Single(start));
                items.push(ClassItem::Single('-'));
                continue;
            }
            items.push(first);
        }
        Err(QaError::new("Unclosed regex character class"))
    }

    fn parse_class_atom(&mut self) -> Result<ClassItem, QaError> {
        let ch = self
            .next()
            .ok_or_else(|| QaError::new("Unexpected end inside character class"))?;
        if ch == '\\' {
            self.parse_escape_item()
        } else {
            Ok(ClassItem::Single(ch))
        }
    }

    fn parse_escape_item(&mut self) -> Result<ClassItem, QaError> {
        let esc = self
            .next()
            .ok_or_else(|| QaError::new("Trailing backslash in regex"))?;
        match esc {
            'd' => Ok(ClassItem::Digit),
            'D' => Ok(ClassItem::NonDigit),
            'w' => Ok(ClassItem::Word),
            'W' => Ok(ClassItem::NonWord),
            's' => Ok(ClassItem::Space),
            'S' => Ok(ClassItem::NonSpace),
            'n' => Ok(ClassItem::Single('\n')),
            'r' => Ok(ClassItem::Single('\r')),
            't' => Ok(ClassItem::Single('\t')),
            'x' => Ok(ClassItem::Single(self.parse_hex_char(2)?)),
            'u' => {
                if self.peek() == Some('{') {
                    self.pos += 1;
                    let start = self.pos;
                    while self.peek().is_some_and(|c| c != '}') {
                        self.pos += 1;
                    }
                    let hex: String = self.chars[start..self.pos].iter().collect();
                    if self.next() != Some('}') {
                        return Err(QaError::new("Unclosed \\u{...} escape"));
                    }
                    let code = u32::from_str_radix(&hex, 16)
                        .map_err(|_| QaError::new("Invalid \\u{...} hex"))?;
                    let ch = char::from_u32(code)
                        .ok_or_else(|| QaError::new("Invalid Unicode scalar"))?;
                    Ok(ClassItem::Single(ch))
                } else {
                    Ok(ClassItem::Single(self.parse_hex_char(4)?))
                }
            }
            'p' => {
                if self.next() != Some('{') {
                    return Err(QaError::new("Expected { after \\p"));
                }
                let start = self.pos;
                while self.peek().is_some_and(|c| c != '}') {
                    self.pos += 1;
                }
                let prop: String = self.chars[start..self.pos].iter().collect();
                if self.next() != Some('}') {
                    return Err(QaError::new("Unclosed \\p{...}"));
                }
                match prop.as_str() {
                    "Cc" => Ok(ClassItem::UnicodeCc),
                    _ => Err(QaError::new(format!(
                        "Unsupported regex property \\p{{{prop}}}"
                    ))),
                }
            }
            other => Ok(ClassItem::Single(other)),
        }
    }

    fn parse_hex_char(&mut self, digits: usize) -> Result<char, QaError> {
        let mut hex = String::with_capacity(digits);
        for _ in 0..digits {
            let c = self
                .next()
                .ok_or_else(|| QaError::new("Incomplete hex escape in regex"))?;
            hex.push(c);
        }
        let code = u32::from_str_radix(&hex, 16).map_err(|_| QaError::new("Invalid hex escape"))?;
        char::from_u32(code).ok_or_else(|| QaError::new("Invalid Unicode scalar"))
    }

    fn parse_quantifier(&mut self, atom: RegexNode) -> Result<RegexNode, QaError> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.pos += 1;
                (0, None)
            }
            Some('+') => {
                self.pos += 1;
                (1, None)
            }
            Some('?') => {
                self.pos += 1;
                (0, Some(1))
            }
            Some('{') => {
                let saved = self.pos;
                if let Some((lo, hi)) = self.try_parse_brace_quantifier() {
                    (lo, hi)
                } else {
                    self.pos = saved;
                    return Ok(atom);
                }
            }
            _ => return Ok(atom),
        };
        let lazy = if self.peek() == Some('?') {
            self.pos += 1;
            true
        } else {
            false
        };
        Ok(RegexNode::Quant {
            inner: Box::new(atom),
            min,
            max,
            lazy,
        })
    }

    fn try_parse_brace_quantifier(&mut self) -> Option<(usize, Option<usize>)> {
        self.pos += 1; // consume '{'
        let lo = self.read_digits()?;
        match self.peek()? {
            '}' => {
                self.pos += 1;
                Some((lo, Some(lo)))
            }
            ',' => {
                self.pos += 1;
                if self.peek() == Some('}') {
                    self.pos += 1;
                    Some((lo, None))
                } else {
                    let hi = self.read_digits()?;
                    if self.next()? != '}' {
                        return None;
                    }
                    Some((lo, Some(hi)))
                }
            }
            _ => None,
        }
    }

    fn read_digits(&mut self) -> Option<usize> {
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
        }
        if self.pos == start {
            return None;
        }
        let s: String = self.chars[start..self.pos].iter().collect();
        s.parse().ok()
    }
}

static REGEX_CACHE: OnceLock<std::sync::Mutex<BTreeMap<String, RegexNode>>> = OnceLock::new();

fn compile_regex(pattern: &str) -> Result<RegexNode, QaError> {
    let cache = REGEX_CACHE.get_or_init(|| std::sync::Mutex::new(BTreeMap::new()));
    {
        let guard = cache.lock().expect("regex cache mutex");
        if let Some(compiled) = guard.get(pattern) {
            return Ok(compiled.clone());
        }
    }
    let parsed = RegexParser::new(pattern).parse()?;
    let mut guard = cache.lock().expect("regex cache mutex");
    guard.insert(pattern.to_owned(), parsed.clone());
    Ok(parsed)
}

fn node_always_anchored_start(node: &RegexNode) -> bool {
    match node {
        RegexNode::AnchorStart => true,
        RegexNode::Seq(items) => items.first().is_some_and(node_always_anchored_start),
        RegexNode::Alt(branches) => branches.iter().all(node_always_anchored_start),
        _ => false,
    }
}

const MAX_REGEX_STEPS: usize = 500_000;

fn match_node(
    node: &RegexNode,
    pos: usize,
    chars: &[char],
    steps: &mut usize,
    cont: &dyn Fn(usize, &mut usize) -> bool,
) -> bool {
    *steps += 1;
    if *steps > MAX_REGEX_STEPS {
        return false;
    }
    match node {
        RegexNode::AnchorStart => pos == 0 && cont(pos, steps),
        RegexNode::AnchorEnd => pos == chars.len() && cont(pos, steps),
        RegexNode::WordBoundary { negated } => {
            let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
            let prev = pos.checked_sub(1).and_then(|i| chars.get(i)).copied();
            let curr = chars.get(pos).copied();
            let boundary = prev.is_some_and(is_word) != curr.is_some_and(is_word);
            boundary != *negated && cont(pos, steps)
        }
        RegexNode::AnyChar => {
            if let Some(&ch) = chars.get(pos)
                && !matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}')
            {
                return cont(pos + 1, steps);
            }
            false
        }
        RegexNode::Class { negated, items } => {
            if let Some(&ch) = chars.get(pos) {
                let any = items.iter().any(|item| item.matches(ch));
                if any != *negated {
                    return cont(pos + 1, steps);
                }
            }
            false
        }
        RegexNode::Lookahead { positive, inner } => {
            let ok = match_node(inner, pos, chars, steps, &|_, _| true);
            (ok == *positive) && cont(pos, steps)
        }
        RegexNode::Seq(nodes) => match_seq(nodes, pos, chars, steps, cont),
        RegexNode::Alt(branches) => branches
            .iter()
            .any(|branch| match_node(branch, pos, chars, steps, cont)),
        RegexNode::Quant {
            inner,
            min,
            max,
            lazy,
        } => {
            let spec = QuantSpec {
                inner,
                min: *min,
                max: *max,
                lazy: *lazy,
            };
            match_quant(&spec, 0, pos, chars, steps, cont)
        }
    }
}

fn match_seq(
    nodes: &[RegexNode],
    pos: usize,
    chars: &[char],
    steps: &mut usize,
    cont: &dyn Fn(usize, &mut usize) -> bool,
) -> bool {
    if let Some((first, rest)) = nodes.split_first() {
        match_node(first, pos, chars, steps, &|next_pos, st| {
            match_seq(rest, next_pos, chars, st, cont)
        })
    } else {
        cont(pos, steps)
    }
}

/// Borrowed view of a `RegexNode::Quant` used while backtracking repetitions.
struct QuantSpec<'a> {
    inner: &'a RegexNode,
    min: usize,
    max: Option<usize>,
    lazy: bool,
}

fn match_quant(
    spec: &QuantSpec<'_>,
    count: usize,
    pos: usize,
    chars: &[char],
    steps: &mut usize,
    cont: &dyn Fn(usize, &mut usize) -> bool,
) -> bool {
    let &QuantSpec {
        inner,
        min,
        max,
        lazy,
    } = spec;
    *steps += 1;
    if *steps > MAX_REGEX_STEPS {
        return false;
    }
    let can_more = max.is_none_or(|m| count < m);
    let can_stop = count >= min;
    if lazy && can_stop && cont(pos, steps) {
        return true;
    }
    if can_more
        && match_node(inner, pos, chars, steps, &|next_pos, st| {
            if next_pos == pos && count + 1 >= min {
                // Prevent zero-width repetition spin after satisfying `min`.
                cont(next_pos, st)
            } else {
                match_quant(spec, count + 1, next_pos, chars, st, cont)
            }
        })
    {
        return true;
    }
    !lazy && can_stop && cont(pos, steps)
}

/// Evaluates an ECMA-262 regular expression pattern against `haystack`.
pub fn ecma_regex_matches(pattern: &str, haystack: &str) -> Result<bool, QaError> {
    let node = compile_regex(pattern)?;
    let chars: Vec<char> = haystack.chars().collect();
    let max_start = if node_always_anchored_start(&node) {
        0
    } else {
        chars.len()
    };
    for start in 0..=max_start {
        let mut steps = 0_usize;
        if match_node(&node, start, &chars, &mut steps, &|_, _| true) {
            return Ok(true);
        }
    }
    Ok(false)
}
