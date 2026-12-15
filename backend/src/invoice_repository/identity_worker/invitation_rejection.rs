use serde_json::Value;

/// Classify only explicit Auth invitation rejections; all other failures remain uncertain.
pub fn invitation_rejection(body: &[u8]) -> Value {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Value::Bool(false);
    };
    let Some(error) = value.as_object() else {
        return Value::Bool(false);
    };
    let status = error.get("status").and_then(Value::as_f64);
    let code = error.get("code").and_then(Value::as_str);
    Value::Bool(definite_rejection(status, code))
}

pub fn definite_rejection(status: Option<f64>, code: Option<&str>) -> bool {
    let definite_rate_rejection =
        status == Some(429.0) && code == Some("over_email_send_rate_limit");
    let definite_address_rejection = (status == Some(400.0) || status == Some(422.0))
        && matches!(
            code,
            Some("email_address_invalid") | Some("email_address_not_authorized")
        );
    definite_rate_rejection || definite_address_rejection
}
