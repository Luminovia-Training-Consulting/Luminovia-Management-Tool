use serde_json::{Value, json};

/// Validate and normalize the caller's mail test request. The confirmed email
/// recipient is resolved by the authenticated Auth path and is not accepted here.
pub fn mail_test_input(body: &[u8]) -> Value {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Value::Null;
    };
    let Some(wrapper) = value.as_object() else {
        return Value::Null;
    };
    if wrapper.len() != 1 || !wrapper.contains_key("input") {
        return Value::Null;
    }
    let Some(input) = wrapper.get("input").and_then(Value::as_object) else {
        return Value::Null;
    };
    if input
        .keys()
        .any(|key| key != "protocol" && key != "send_to_self")
    {
        return Value::Null;
    }
    let Some(protocol) = input.get("protocol").and_then(Value::as_str) else {
        return Value::Null;
    };
    if protocol != "smtp" && protocol != "imap" {
        return Value::Null;
    }
    let send_to_self = match input.get("send_to_self") {
        None => false,
        Some(Value::Bool(true)) if protocol == "smtp" => true,
        Some(_) => return Value::Null,
    };
    if send_to_self {
        json!({"protocol":protocol,"send_to_self":true})
    } else {
        json!({"protocol":protocol})
    }
}
