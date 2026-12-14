use super::generated::{ACTIONS, OPERATIONS, TARGETS, VERSIONS};
use super::*;
use serde_json::{Value, json};
use std::sync::LazyLock;

static OPERATIONS_MAP: LazyLock<BTreeMap<&'static str, Method>> =
    LazyLock::new(|| OPERATIONS.iter().copied().collect());
static ACTIONS_MAP: LazyLock<BTreeMap<&'static str, ActionMethods<'static>>> =
    LazyLock::new(|| ACTIONS.iter().copied().collect());
static TARGETS_MAP: LazyLock<BTreeMap<&'static str, &'static str>> =
    LazyLock::new(|| TARGETS.iter().copied().collect());
static VERSIONS_MAP: LazyLock<BTreeMap<&'static str, &'static str>> =
    LazyLock::new(|| VERSIONS.iter().copied().collect());
static TOKEN_ROUTES: &[(&str, TokenRoute)] = &[
    (
        "token_planning_targets",
        TokenRoute {
            method: Method::Get,
            kind: TokenKind::PlanningTargets,
        },
    ),
    (
        "token_planning_plan",
        TokenRoute {
            method: Method::Patch,
            kind: TokenKind::PlanningPlan,
        },
    ),
];

fn method(value: &str) -> Method {
    match value {
        "GET" => Method::Get,
        "PUT" => Method::Put,
        "PATCH" => Method::Patch,
        "DELETE" => Method::Delete,
        "OPTIONS" => Method::Options,
        _ => Method::Other,
    }
}
pub fn method_name(value: Method) -> &'static str {
    match value {
        Method::Get => "GET",
        Method::Put => "PUT",
        Method::Patch => "PATCH",
        Method::Delete => "DELETE",
        Method::Options => "OPTIONS",
        Method::Other => "OTHER",
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    path: String,
    method: String,
    origin: bool,
    fields: Option<BTreeMap<String, Value>>,
}
fn field(value: &Value) -> JsonValue<'_> {
    match value {
        Value::String(s) => JsonValue::String(s),
        Value::Bool(v) => JsonValue::Boolean(*v),
        Value::Number(v) => v
            .as_f64()
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Other),
        Value::Null => JsonValue::Null,
        _ => JsonValue::Other,
    }
}
/// Dispatch before authentication. A second call for constrained writes
/// carries only the required fields, never a bearer or a complete request.
pub fn resolve(body: &[u8]) -> Value {
    let Ok(input) = serde_json::from_slice::<Request>(body) else {
        return Value::Null;
    };
    let mut fields = Vec::with_capacity(3);
    let (operation, allowed, error) = match registered(&input.path, &input.method, input.origin) {
        Outcome::Denied {
            error,
            operation,
            allow,
        } => (operation, allow, Some(error)),
        Outcome::Preflight { operation, allow } => (Some(operation), allow, None),
        Outcome::Dispatch(mut d) => {
            if let Some(action) = d.action {
                fields.push(action.argument);
            }
            fields.extend(
                [
                    d.action.and_then(|a| a.target).or(d.put_target),
                    d.action.and_then(|a| a.version).or(d.put_version),
                ]
                .into_iter()
                .flatten()
                .filter(|v| !v.is_empty()),
            );
            let operation = d.operation;
            let allowed = std::mem::take(&mut d.allowed);
            let error = input.fields.as_ref().and_then(|values| {
                let parsed = values
                    .iter()
                    .map(|(key, value)| (key.as_str(), field(value)))
                    .collect();
                validate_object(&after_bearer_format_gate(d), &parsed).err()
            });
            (Some(operation), allowed, error)
        }
    };
    let token = TOKEN_ROUTES
        .iter()
        .any(|(name, _)| Some(*name) == operation);
    let allowed = allowed.into_iter().map(method_name).collect::<Vec<_>>();
    json!({"operation":operation,"allowed":allowed,"token":token,"fields":fields,"error":error.map(|e|e.as_str())})
}

pub fn registered<'a>(path: &'a str, verb: &str, origin: bool) -> Outcome<'a> {
    let registries = Registries {
        tokens: TOKEN_ROUTES,
        actions: &ACTIONS_MAP,
        operations: &OPERATIONS_MAP,
        put_targets: &TARGETS_MAP,
        put_versions: &VERSIONS_MAP,
    };
    dispatch(path, method(verb), origin, registries)
}
pub fn validate_arguments(
    d: Dispatch<'_>,
    object: &serde_json::Map<String, Value>,
) -> Result<(), ErrorCode> {
    let parsed = object
        .iter()
        .map(|(key, value)| (key.as_str(), field(value)))
        .collect();
    validate_object(&after_bearer_format_gate(d), &parsed)
}
