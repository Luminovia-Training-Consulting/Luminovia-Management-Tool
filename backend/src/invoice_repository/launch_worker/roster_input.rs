use crate::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    query: Vec<(String, String)>,
}

/// Preserve duplicate query parameters until their cardinality has been checked.
pub fn roster_input(body: &[u8]) -> Value {
    let Ok(input) = serde_json::from_slice::<Query>(body) else {
        return Value::Null;
    };
    let (mut role_name, mut after, mut rlid, mut limit) = (None, None, None, None);
    for (name, value) in &input.query {
        let field = match name.as_str() {
            "role" => &mut role_name,
            "after" => &mut after,
            "rlid" => &mut rlid,
            "limit" => &mut limit,
            _ => continue,
        };
        if field.replace(value.as_str()).is_some() {
            return Value::Null;
        }
    }
    let role = role_name.map(|name| {
        name.strip_prefix("http://purl.imsglobal.org/vocab/lis/v2/membership#")
            .unwrap_or(name)
    });
    if role.is_some_and(|role| !matches!(role, "Instructor" | "Learner"))
        || after.is_some_and(|s| parse_uuid_bytes(s).is_err())
        || rlid.is_some_and(|s| parse_uuid_bytes(s).is_err())
    {
        return Value::Null;
    }
    let raw = limit.unwrap_or("100");
    let limit = match raw.parse::<u16>() {
        Ok(n) if (1..=200).contains(&n) && raw == n.to_string() => n,
        _ => return Value::Null,
    };
    json!({"roleName":role_name,"role":role,"after":after,"limit":limit,"rlid":rlid})
}
