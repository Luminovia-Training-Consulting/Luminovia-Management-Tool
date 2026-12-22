//! Pure, staged routing and request validation for the Portal HTTP aliases.
//!
//! The caller checks the origin allowlist before invoking this module. Registries
//! are borrowed from the existing caller, so this module never maintains a
//! second operation or action list.

use std::collections::BTreeMap;

#[cfg(feature = "finance-db")]
mod registry;
#[cfg(feature = "finance-db")]
pub use registry::{covered_by, valid_contract};
#[cfg(feature = "finance-db")]
mod wire {
    use super::*;
    use serde_json::{Value, json};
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

    pub(super) fn method(value: &str) -> Method {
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
        let (operation, allowed, error) = match registered(&input.path, &input.method, input.origin)
        {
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
        dispatch(
            path,
            method(verb),
            origin,
            super::registry::load(TOKEN_ROUTES),
        )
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
}
#[cfg(feature = "finance-db")]
pub use wire::{method_name, registered, resolve, validate_arguments};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Method {
    Get,
    Put,
    Patch,
    Delete,
    Options,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JsonValue<'a> {
    String(&'a str),
    Boolean(bool),
    Number(f64),
    Null,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "finance-db", derive(serde::Deserialize), serde(untagged))]
pub enum ActionValue<'a> {
    String(#[cfg_attr(feature = "finance-db", serde(borrow))] &'a str),
    Boolean(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Action<'a> {
    pub argument: &'a str,
    pub values: &'a [ActionValue<'a>],
    pub target: Option<&'a str>,
    pub version: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActionMethods<'a> {
    /// Methods in the source registry's order, paired with their action rules.
    pub ordered: &'a [(Method, Action<'a>)],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Registries<'a> {
    pub tokens: &'a [(&'a str, TokenRoute)],
    pub actions: &'a BTreeMap<&'a str, ActionMethods<'a>>,
    pub operations: &'a BTreeMap<&'a str, Method>,
    pub put_targets: &'a BTreeMap<&'a str, &'a str>,
    pub put_versions: &'a BTreeMap<&'a str, &'a str>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorCode {
    NotFound,
    BrowserOriginDenied,
    MethodNotAllowed,
    AuthenticationRequired,
    InvalidRequest,
    ActionNotAllowed,
    ExistingRecordIdRequired,
    ExistingRecordVersionRequired,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::BrowserOriginDenied => "browser_origin_denied",
            Self::MethodNotAllowed => "method_not_allowed",
            Self::AuthenticationRequired => "authentication_required",
            Self::InvalidRequest => "invalid_request",
            Self::ActionNotAllowed => "action_not_allowed",
            Self::ExistingRecordIdRequired => "existing_record_id_required",
            Self::ExistingRecordVersionRequired => "existing_record_version_required",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dispatch<'a> {
    pub operation: &'a str,
    pub method: Method,
    /// Ordered route methods with OPTIONS appended for the HTTP Allow header.
    pub allowed: Vec<Method>,
    pub token_kind: Option<TokenKind>,
    pub action: Option<Action<'a>>,
    pub put_target: Option<&'a str>,
    pub put_version: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Validated<'a> {
    dispatch: Dispatch<'a>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TokenKind {
    PlanningTargets,
    PlanningPlan,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TokenRoute {
    pub method: Method,
    pub kind: TokenKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome<'a> {
    Dispatch(Dispatch<'a>),
    Preflight {
        operation: &'a str,
        allow: Vec<Method>,
    },
    Denied {
        error: ErrorCode,
        operation: Option<&'a str>,
        allow: Vec<Method>,
    },
}

/// Route shape must match the TypeScript anchored path expression exactly.
pub fn operation_from_path(path: &str) -> Option<&str> {
    let tail = path
        .strip_prefix("/functions/v1/portal-api/v1/")
        .or_else(|| path.strip_prefix("/portal-api/v1/"))?;
    if tail.is_empty()
        || !tail.as_bytes()[0].is_ascii_lowercase()
        || !tail
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return None;
    }
    Some(tail)
}

/// Perform path and registry dispatch before the auth-format/type gate.
pub fn dispatch<'a>(
    path: &'a str,
    method: Method,
    has_origin: bool,
    registries: Registries<'a>,
) -> Outcome<'a> {
    let Some(operation) = operation_from_path(path) else {
        return Outcome::Denied {
            error: ErrorCode::NotFound,
            operation: None,
            allow: Vec::new(),
        };
    };
    let action_methods = registries.actions.get(operation).copied();
    let token_route = registries
        .tokens
        .iter()
        .find(|(name, _)| *name == operation)
        .map(|(_, token)| *token);
    let token_method = token_route.map(|token| token.method);
    let action = action_methods.and_then(|actions| actions.for_method(method));
    let token_kind = token_route.map(|token| token.kind);

    let allowed: Vec<Method> = if let Some(token_method) = token_method {
        if matches!(
            token_method,
            Method::Get | Method::Put | Method::Patch | Method::Delete
        ) {
            vec![token_method]
        } else {
            Vec::new()
        }
    } else if let Some(actions) = action_methods {
        actions.methods()
    } else if let Some(registered_method) = registries.operations.get(operation).copied() {
        if matches!(
            registered_method,
            Method::Get | Method::Put | Method::Patch | Method::Delete
        ) {
            vec![registered_method]
        } else {
            Vec::new()
        }
    } else {
        return Outcome::Denied {
            error: ErrorCode::NotFound,
            operation: None,
            allow: Vec::new(),
        };
    };
    if allowed.is_empty() {
        return Outcome::Denied {
            error: ErrorCode::NotFound,
            operation: None,
            allow: Vec::new(),
        };
    }
    if token_method.is_some() && has_origin {
        return Outcome::Denied {
            error: ErrorCode::BrowserOriginDenied,
            operation: Some(operation),
            allow: Vec::new(),
        };
    }
    if method == Method::Options {
        return Outcome::Preflight {
            operation,
            allow: with_options(allowed),
        };
    }
    if !allowed.contains(&method) {
        return Outcome::Denied {
            error: ErrorCode::MethodNotAllowed,
            operation: Some(operation),
            allow: with_options(allowed),
        };
    }
    let allowed = with_options(allowed);
    Outcome::Dispatch(Dispatch {
        operation,
        method,
        allowed,
        token_kind,
        action,
        put_target: if method == Method::Put {
            registries.put_targets.get(operation).copied()
        } else {
            None
        },
        put_version: if method == Method::Put {
            registries.put_versions.get(operation).copied()
        } else {
            None
        },
    })
}

impl<'a> ActionMethods<'a> {
    fn for_method(self, method: Method) -> Option<Action<'a>> {
        self.ordered
            .iter()
            .find(|(candidate, _)| *candidate == method)
            .map(|(_, action)| *action)
    }

    fn methods(self) -> Vec<Method> {
        self.ordered.iter().map(|(method, _)| *method).collect()
    }
}

fn with_options(mut allowed: Vec<Method>) -> Vec<Method> {
    allowed.push(Method::Options);
    allowed
}

/// Continue after the caller has completed bearer syntax and type checks.
pub fn after_bearer_format_gate(dispatch: Dispatch<'_>) -> Validated<'_> {
    Validated { dispatch }
}

/// Validate parsed object fields after bearer format/type validation.
pub fn validate_object<'a>(
    validated: &Validated<'a>,
    fields: &BTreeMap<&str, JsonValue<'_>>,
) -> Result<(), ErrorCode> {
    let dispatch = &validated.dispatch;
    if dispatch.method != Method::Get {
        if let Some(action) = dispatch.action {
            let value = fields
                .get(action.argument)
                .copied()
                .unwrap_or(JsonValue::Null);
            let action_value = match value {
                JsonValue::String(value) => Some(ActionValue::String(value)),
                JsonValue::Boolean(value) => Some(ActionValue::Boolean(value)),
                _ => None,
            };
            if !action_value.is_some_and(|value| action.values.contains(&value)) {
                return Err(ErrorCode::ActionNotAllowed);
            }
        }
        // JS's `action?.target ?? putTarget` semantics: an empty action option
        // suppresses the fallback, while an absent option uses it.
        let target_name = match dispatch.action.and_then(|action| action.target) {
            Some(name) => (!name.is_empty()).then_some(name),
            None => dispatch.put_target.filter(|name| !name.is_empty()),
        };
        if let Some(target_name) = target_name {
            if let Some(JsonValue::String(value)) = fields.get(target_name) {
                if !value.is_empty() && !crate::identifiers::is_uuid_any_case(value) {
                    return Err(ErrorCode::ExistingRecordIdRequired);
                }
                if value.is_empty() {
                    return Err(ErrorCode::ExistingRecordIdRequired);
                }
            } else {
                return Err(ErrorCode::ExistingRecordIdRequired);
            }
        }
        let version_name = match dispatch.action.and_then(|action| action.version) {
            Some(name) => (!name.is_empty()).then_some(name),
            None => dispatch.put_version.filter(|name| !name.is_empty()),
        };
        if let Some(version_name) = version_name {
            let Some(JsonValue::Number(version)) = fields.get(version_name) else {
                return Err(ErrorCode::ExistingRecordVersionRequired);
            };
            if !is_safe_positive_integer(*version) {
                return Err(ErrorCode::ExistingRecordVersionRequired);
            }
        }
    }
    Ok(())
}

fn is_safe_positive_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && (1.0..=9_007_199_254_740_991.0).contains(&value)
}

#[cfg(test)]
mod tests {
    use super::*;

    static SAVE_ACTION_VALUES: &[ActionValue<'static>] = &[ActionValue::String("save")];
    static UPDATE_ACTION_VALUES: &[ActionValue<'static>] = &[ActionValue::String("update")];
    static SAVE_ACTION: Action<'static> = Action {
        argument: "p_action",
        values: SAVE_ACTION_VALUES,
        target: Some("p_id"),
        version: Some("p_version"),
    };
    static EMPTY_OVERRIDE_ACTION: Action<'static> = Action {
        argument: "p_action",
        values: SAVE_ACTION_VALUES,
        target: Some(""),
        version: Some(""),
    };
    static UPDATE_ACTION: Action<'static> = Action {
        argument: "p_action",
        values: UPDATE_ACTION_VALUES,
        target: None,
        version: None,
    };
    static SAVE_RULES: &[(Method, Action<'static>)] = &[(Method::Put, SAVE_ACTION)];
    static EMPTY_OVERRIDE_RULES: &[(Method, Action<'static>)] =
        &[(Method::Put, EMPTY_OVERRIDE_ACTION)];
    static REVERSED_RULES: &[(Method, Action<'static>)] =
        &[(Method::Delete, SAVE_ACTION), (Method::Put, SAVE_ACTION)];
    static UPDATE_RULES: &[(Method, Action<'static>)] = &[(Method::Patch, UPDATE_ACTION)];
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

    fn registries<'a>(
        actions: &'a BTreeMap<&'a str, ActionMethods<'a>>,
        operations: &'a BTreeMap<&'a str, Method>,
        targets: &'a BTreeMap<&'a str, &'a str>,
        versions: &'a BTreeMap<&'a str, &'a str>,
    ) -> Registries<'a> {
        Registries {
            tokens: TOKEN_ROUTES,
            actions,
            operations,
            put_targets: targets,
            put_versions: versions,
        }
    }

    fn no_actions() -> BTreeMap<&'static str, ActionMethods<'static>> {
        BTreeMap::new()
    }

    #[test]
    fn path_is_anchored_and_ascii_exact() {
        assert_eq!(operation_from_path("/portal-api/v1/read_2"), Some("read_2"));
        assert_eq!(
            operation_from_path("/functions/v1/portal-api/v1/read"),
            Some("read")
        );
        for path in [
            "/portal-api/v1/Read",
            "/portal-api/v1/_read",
            "/portal-api/v1/read/",
            "/prefix/portal-api/v1/read",
            "/portal-api/v1/read?x=1",
        ] {
            assert_eq!(operation_from_path(path), None, "{path}");
        }
    }

    #[test]
    fn dispatch_registry_precedence_overlap_and_empty_actions() {
        let mut actions = no_actions();
        actions.insert(
            "token_planning_plan",
            ActionMethods {
                ordered: UPDATE_RULES,
            },
        );
        actions.insert("empty", ActionMethods { ordered: &[] });
        let mut operations = BTreeMap::new();
        operations.insert("token_planning_plan", Method::Put);
        operations.insert("empty", Method::Get);
        operations.insert("plain", Method::Get);
        let targets = BTreeMap::new();
        let versions = BTreeMap::new();
        let registry = registries(&actions, &operations, &targets, &versions);

        let Outcome::Dispatch(overlap) = dispatch(
            "/portal-api/v1/token_planning_plan",
            Method::Patch,
            false,
            registry,
        ) else {
            panic!()
        };
        assert_eq!(overlap.allowed, vec![Method::Patch, Method::Options]);
        assert_eq!(overlap.token_kind, Some(TokenKind::PlanningPlan));
        assert!(overlap.action.is_some());
        assert_eq!(
            dispatch(
                "/portal-api/v1/token_planning_plan",
                Method::Put,
                false,
                registry
            ),
            Outcome::Denied {
                error: ErrorCode::MethodNotAllowed,
                operation: Some("token_planning_plan"),
                allow: vec![Method::Patch, Method::Options]
            }
        );
        assert_eq!(
            dispatch("/portal-api/v1/empty", Method::Get, false, registry),
            Outcome::Denied {
                error: ErrorCode::NotFound,
                operation: None,
                allow: vec![]
            }
        );
        assert_eq!(
            dispatch("/portal-api/v1/plain", Method::Get, false, registry),
            Outcome::Dispatch(Dispatch {
                operation: "plain",
                method: Method::Get,
                allowed: vec![Method::Get, Method::Options],
                token_kind: None,
                action: None,
                put_target: None,
                put_version: None
            })
        );

        let reversed = [(
            "reversed",
            ActionMethods {
                ordered: REVERSED_RULES,
            },
        )];
        let reversed_actions = reversed.into_iter().collect();
        let reversed_registry = Registries {
            actions: &reversed_actions,
            ..registry
        };
        let Outcome::Preflight { allow, .. } = dispatch(
            "/portal-api/v1/reversed",
            Method::Options,
            false,
            reversed_registry,
        ) else {
            panic!()
        };
        assert_eq!(allow, vec![Method::Delete, Method::Put, Method::Options]);
    }

    #[test]
    fn token_origin_denial_precedes_options_and_method_rejection() {
        let actions = no_actions();
        let operations = BTreeMap::new();
        let targets = BTreeMap::new();
        let versions = BTreeMap::new();
        let registry = registries(&actions, &operations, &targets, &versions);
        for method in [Method::Options, Method::Put] {
            assert_eq!(
                dispatch(
                    "/portal-api/v1/token_planning_targets",
                    method,
                    true,
                    registry
                ),
                Outcome::Denied {
                    error: ErrorCode::BrowserOriginDenied,
                    operation: Some("token_planning_targets"),
                    allow: vec![]
                }
            );
        }
        let Outcome::Preflight { operation, allow } = dispatch(
            "/portal-api/v1/token_planning_targets",
            Method::Options,
            false,
            registry,
        ) else {
            panic!()
        };
        assert_eq!(operation, "token_planning_targets");
        assert_eq!(allow, vec![Method::Get, Method::Options]);
        assert_eq!(
            dispatch(
                "/portal-api/v1/token_planning_targets",
                Method::Put,
                false,
                registry
            ),
            Outcome::Denied {
                error: ErrorCode::MethodNotAllowed,
                operation: Some("token_planning_targets"),
                allow: vec![Method::Get, Method::Options]
            }
        );
        let invalid_tokens = &[(
            "token_planning_targets",
            TokenRoute {
                method: Method::Other,
                kind: TokenKind::PlanningTargets,
            },
        )];
        let invalid_registry = Registries {
            tokens: invalid_tokens,
            ..registry
        };
        assert_eq!(
            dispatch(
                "/portal-api/v1/token_planning_targets",
                Method::Get,
                false,
                invalid_registry
            ),
            Outcome::Denied {
                error: ErrorCode::NotFound,
                operation: None,
                allow: vec![]
            }
        );
    }

    #[test]
    fn bearer_gate_precedes_object_validation_and_get_bypasses_action_validation() {
        let mut actions = no_actions();
        actions.insert(
            "write",
            ActionMethods {
                ordered: SAVE_RULES,
            },
        );
        let mut operations = BTreeMap::new();
        operations.insert("write", Method::Put);
        operations.insert("read", Method::Get);
        let targets = BTreeMap::new();
        let versions = BTreeMap::new();
        let registry = registries(&actions, &operations, &targets, &versions);
        let Outcome::Dispatch(write) =
            dispatch("/portal-api/v1/write", Method::Put, false, registry)
        else {
            panic!()
        };
        let validated = after_bearer_format_gate(write);
        assert_eq!(
            validate_object(&validated, &BTreeMap::new()),
            Err(ErrorCode::ActionNotAllowed)
        );

        let Outcome::Dispatch(read) = dispatch("/portal-api/v1/read", Method::Get, false, registry)
        else {
            panic!()
        };
        let validated_read = after_bearer_format_gate(read);
        assert_eq!(validate_object(&validated_read, &BTreeMap::new()), Ok(()));
    }

    #[test]
    fn action_types_empty_overrides_uuid_and_version_boundaries() {
        let mut actions = no_actions();
        actions.insert(
            "save",
            ActionMethods {
                ordered: EMPTY_OVERRIDE_RULES,
            },
        );
        actions.insert(
            "regular",
            ActionMethods {
                ordered: SAVE_RULES,
            },
        );
        let mut operations = BTreeMap::new();
        operations.insert("save", Method::Put);
        operations.insert("regular", Method::Put);
        let mut targets = BTreeMap::new();
        targets.insert("save", "p_fallback_id");
        let mut versions = BTreeMap::new();
        versions.insert("save", "p_fallback_version");
        let registry = registries(&actions, &operations, &targets, &versions);
        let Outcome::Dispatch(save) = dispatch("/portal-api/v1/save", Method::Put, false, registry)
        else {
            panic!()
        };
        assert_eq!(save.put_target, Some("p_fallback_id"));
        let validated_save = after_bearer_format_gate(save);
        let mut fields = BTreeMap::new();
        fields.insert("p_action", JsonValue::String("save"));
        fields.insert("p_fallback_id", JsonValue::String("not-a-uuid"));
        assert_eq!(validate_object(&validated_save, &fields), Ok(()));

        let Outcome::Dispatch(regular) =
            dispatch("/portal-api/v1/regular", Method::Put, false, registry)
        else {
            panic!()
        };
        let validated_regular = after_bearer_format_gate(regular);
        let mut fields = BTreeMap::new();
        fields.insert("p_action", JsonValue::Boolean(true));
        assert_eq!(
            validate_object(&validated_regular, &fields),
            Err(ErrorCode::ActionNotAllowed)
        );
        fields.insert("p_action", JsonValue::String("save"));
        fields.insert(
            "p_id",
            JsonValue::String("ABCDEF12-3456-7890-ABCD-EF1234567890"),
        );
        fields.insert("p_version", JsonValue::Number(9_007_199_254_740_991.0));
        assert_eq!(validate_object(&validated_regular, &fields), Ok(()));
        fields.insert("p_version", JsonValue::Number(9_007_199_254_740_992.0));
        assert_eq!(
            validate_object(&validated_regular, &fields),
            Err(ErrorCode::ExistingRecordVersionRequired)
        );
        fields.insert("p_version", JsonValue::Number(1.5));
        assert_eq!(
            validate_object(&validated_regular, &fields),
            Err(ErrorCode::ExistingRecordVersionRequired)
        );
        fields.insert("p_version", JsonValue::Number(1.0));
        fields.insert(
            "p_id",
            JsonValue::String("00000000-0000-0000-0000-00000000000g"),
        );
        assert_eq!(
            validate_object(&validated_regular, &fields),
            Err(ErrorCode::ExistingRecordIdRequired)
        );
    }
}
