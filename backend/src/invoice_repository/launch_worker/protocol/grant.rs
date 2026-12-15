use serde_json::{Value, json};

pub(super) fn project(input: &Value) -> Option<Value> {
    let course = input.get("course")?.as_str()?;
    crate::identifiers::parse_uuid_bytes(course).ok()?;
    let initiation_value = input.get("initiation")?;
    let jwks_value = input.get("jwks")?;
    let initiation = super::https(initiation_value)?;
    let jwks = super::https(jwks_value)?;
    if initiation.origin() != jwks.origin() {
        return None;
    }
    let roster = input.get("roster")?.as_bool()?;
    let grades = input.get("grades")?.as_bool()?;
    let key = input.get("key")?;
    if key.get("alg").is_some_and(Value::is_null) || key.get("use").is_some_and(Value::is_null) {
        return None;
    }
    crate::invoice_repository::lti::setup::jwk(key).ok()?;
    super::super::assertion::public_key(key, key["kid"].as_str()?).ok()?;
    Some(json!({
        "course": course,
        "initiation": initiation_value.as_str()?,
        "jwks": jwks_value.as_str()?,
        "key": key,
        "roster": roster,
        "grades": grades,
    }))
}
