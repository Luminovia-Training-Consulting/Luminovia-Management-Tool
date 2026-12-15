use crate::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    query: Vec<(String, String)>,
}

/// Typed result shared by the private IPC command and the native HTTP adapter.
/// Keeping query cardinality checks here avoids parsing a worker-produced JSON
/// object back into a second representation on the HTTP path.
pub struct RosterInput<'a> {
    pub role_name: Option<&'a str>,
    pub role: Option<&'a str>,
    pub after: Option<&'a str>,
    pub limit: u16,
    pub rlid: Option<&'a str>,
}

pub fn parse_roster_query(query: &[(String, String)]) -> Option<RosterInput<'_>> {
    let (mut role_name, mut after, mut rlid, mut limit) = (None, None, None, None);
    for (name, value) in query {
        let field = match name.as_str() {
            "role" => &mut role_name,
            "after" => &mut after,
            "rlid" => &mut rlid,
            "limit" => &mut limit,
            _ => continue,
        };
        if field.replace(value.as_str()).is_some() {
            return None;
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
        return None;
    }
    let raw = limit.unwrap_or("100");
    let limit = match raw.parse::<u16>() {
        Ok(n) if (1..=200).contains(&n) && raw == n.to_string() => n,
        _ => return None,
    };
    Some(RosterInput {
        role_name,
        role,
        after,
        limit,
        rlid,
    })
}

/// Preserve duplicate query parameters until their cardinality has been checked.
pub fn roster_input(body: &[u8]) -> Value {
    let Ok(input) = serde_json::from_slice::<Query>(body) else {
        return Value::Null;
    };
    let Some(parsed) = parse_roster_query(&input.query) else {
        return Value::Null;
    };
    json!({"roleName":parsed.role_name,"role":parsed.role,"after":parsed.after,
        "limit":parsed.limit,"rlid":parsed.rlid})
}
