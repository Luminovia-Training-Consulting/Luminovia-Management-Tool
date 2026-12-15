use serde_json::{Value, json};

fn whitespace(c: char) -> bool {
    matches!(c,
        '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' |
        '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' |
        '\u{205f}' | '\u{3000}' | '\u{feff}')
}
fn trim_js(s: &str) -> &str {
    s.trim_matches(whitespace)
}
fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}
fn uuid(s: &str) -> bool {
    super::parse_uuid_bytes(s).is_ok()
}
fn email(s: &str) -> Option<String> {
    let value = trim_js(s);
    let (local, domain) = value.split_once('@')?;
    if local.is_empty() || domain.is_empty() || local.chars().any(|c| whitespace(c) || c == '@') {
        return None;
    }
    if !domain
        .char_indices()
        .any(|(i, c)| c == '.' && i > 0 && i + 1 < domain.len())
    {
        return None;
    }
    if domain.chars().any(|c| whitespace(c) || c == '@') {
        return None;
    }
    if js_len(value) > 254 {
        return None;
    }
    Some(value.to_lowercase())
}
fn object(value: &Value) -> Option<&serde_json::Map<String, Value>> {
    value.as_object()
}
fn allowed_keys(value: &serde_json::Map<String, Value>, allowed: &[&str]) -> bool {
    value.keys().all(|k| allowed.contains(&k.as_str()))
}
fn string(value: &Value) -> Option<&str> {
    value.as_str()
}
fn account(input: &Value) -> Option<Value> {
    let obj = object(input)?;
    if !allowed_keys(
        obj,
        &[
            "email",
            "display_name",
            "role",
            "organisation_id",
            "idempotency_key",
        ],
    ) {
        return None;
    }
    let address = email(string(obj.get("email")?)?)?;
    let display = match obj.get("display_name") {
        None => "",
        Some(v) => string(v)?,
    };
    if js_len(display) > 120 {
        return None;
    }
    let role = match obj.get("role") {
        None => "lecturer",
        Some(v) => string(v)?,
    };
    if !super::roles_input::ROLES.contains(&role) {
        return None;
    }
    let organisation = obj.get("organisation_id").unwrap_or(&Value::Null);
    if !organisation.is_null() && !uuid(string(organisation)?) {
        return None;
    }
    if role != "client" && !organisation.is_null() {
        return None;
    }
    let idem = string(obj.get("idempotency_key")?)?;
    if !uuid(idem) {
        return None;
    }
    Some(
        json!({"email":address,"display_name":trim_js(display),"role":role,"organisation_id":organisation,"idempotency_key":idem}),
    )
}
fn participant(input: &Value) -> Option<Value> {
    let obj = object(input)?;
    if !allowed_keys(
        obj,
        &[
            "email",
            "display_name",
            "organisation_id",
            "class_id",
            "idempotency_key",
        ],
    ) {
        return None;
    }
    let address = email(string(obj.get("email")?)?)?;
    let display = trim_js(string(obj.get("display_name")?)?);
    if display.is_empty() || js_len(display) > 120 {
        return None;
    }
    let organisation = string(obj.get("organisation_id")?)?;
    if !uuid(organisation) {
        return None;
    }
    let idem = string(obj.get("idempotency_key")?)?;
    if !uuid(idem) {
        return None;
    }
    let mut result = json!({"email":address,"display_name":display,"role":"participant","organisation_id":organisation,"idempotency_key":idem});
    if let Some(class) = obj.get("class_id") {
        let class = string(class)?;
        if !uuid(class) {
            return None;
        }
        result["class_id"] = json!(class);
    }
    Some(result)
}
pub(in crate::invoice_repository) fn lecturer(input: &Value) -> Option<Value> {
    let obj = object(input)?;
    if !allowed_keys(obj, &["email", "display_name", "idempotency_key"]) {
        return None;
    }
    let address = email(string(obj.get("email")?)?)?;
    let idem = string(obj.get("idempotency_key")?)?;
    if !uuid(idem) {
        return None;
    }
    let display = match obj.get("display_name") {
        None => "",
        Some(v) => string(v)?,
    };
    if js_len(display) > 120 {
        return None;
    }
    Some(json!({"email":address,"display_name":trim_js(display),"idempotency_key":idem}))
}

/// Academy placement is distinct from internal client membership. A retry
/// takes only the address and request key, with the role loaded from storage.
fn academy(kind: &str, input: &Value) -> Option<Value> {
    let mut fields = object(input)?.clone();
    let (mode, role, organisation, course) = match kind {
        "academy_retry" => {
            if !allowed_keys(&fields, &["email", "idempotency_key"]) {
                return None;
            }
            (json!("invite"), json!("lecturer"), Value::Null, Value::Null)
        }
        "academy_company" => {
            let course = fields.remove("course_id")?;
            if !uuid(course.as_str()?) {
                return None;
            }
            (json!("invite"), json!("participant"), Value::Null, course)
        }
        "academy" => {
            let mode = fields.remove("mode")?;
            let role = fields.remove("role")?;
            let organisation = fields.remove("organisation_id")?;
            if !matches!(mode.as_str()?, "invite" | "password") {
                return None;
            }
            match role.as_str()? {
                "participant" | "client" if uuid(organisation.as_str()?) => {}
                "lecturer" | "management" if organisation.is_null() => {}
                _ => return None,
            }
            (mode, role, organisation, Value::Null)
        }
        _ => return None,
    };
    let mut invitation = lecturer(&Value::Object(fields))?;
    if kind != "academy_retry" && invitation["display_name"].as_str()?.is_empty() {
        return None;
    }
    invitation["role"] = role;
    invitation["organisation_id"] = organisation;
    Some(json!({"mode":mode, "invitation":invitation, "course":course}))
}

/// Parse and normalize one of the invitation request bodies without side effects.
pub fn normalize_invitation(body: &[u8]) -> Value {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Value::Null;
    };
    normalize_invitation_value(&value)
}

/// Typed adapter for native worker callers. The byte entry point remains for
/// existing IPC consumers, while policy is shared without a JSON round trip.
pub fn normalize_invitation_value(value: &Value) -> Value {
    let Some(obj) = value.as_object() else {
        return Value::Null;
    };
    if obj.len() != 2 || !obj.contains_key("kind") || !obj.contains_key("input") {
        return Value::Null;
    }
    let (Some(kind), Some(input)) = (obj.get("kind").and_then(Value::as_str), obj.get("input"))
    else {
        return Value::Null;
    };
    match kind {
        "academy" | "academy_company" | "academy_retry" => academy(kind, input),
        "account" => account(input),
        "participant" => participant(input),
        "lecturer" => lecturer(input),
        _ => None,
    }
    .unwrap_or(Value::Null)
}

/// Resolve a direct creation without receiving any credentials. Participant
/// placement belongs to the reservation, never to the Auth account payload.
pub fn account_creation_input(body: &[u8]) -> Value {
    serde_json::from_slice::<Value>(body)
        .map(account_creation_input_value)
        .unwrap_or(Value::Null)
}

pub fn account_creation_input_value(input: Value) -> Value {
    creation(input).unwrap_or(Value::Null)
}

fn creation(mut envelope: Value) -> Option<Value> {
    if envelope.as_object()?.len() != 1 {
        return None;
    }
    let input = envelope.get_mut("input")?;
    let fields = input.as_object_mut()?;
    let class = fields.remove("class_id").unwrap_or(Value::Null);
    let company = if fields.get("role")?.as_str()? == "participant" {
        fields.remove("organisation_id").unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    if (!company.is_null() && !uuid(company.as_str()?))
        || (!class.is_null() && (company.is_null() || !uuid(class.as_str()?)))
    {
        return None;
    }
    let account = account(input)?;
    if account["display_name"].as_str()?.is_empty()
        || (account["role"] == "client" && account["organisation_id"].is_null())
    {
        return None;
    }
    Some(json!({"creation":account, "participantCompany":company,"class_id":class}))
}
