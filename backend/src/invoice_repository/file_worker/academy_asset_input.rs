use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssetQuery {
    mode: String,
    query: [(String, String); 2],
}

/// Require exactly one mode and one canonical, nonnegative version.
pub fn academy_asset_input(body: &[u8]) -> Value {
    let Ok(input) = serde_json::from_slice::<AssetQuery>(body) else {
        return Value::Null;
    };
    if !matches!(input.mode.as_str(), "academy-logo" | "academy-pwa-icon") {
        return Value::Null;
    }
    let get = |key| {
        input
            .query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    };
    if get("mode") != Some(input.mode.as_str()) {
        return Value::Null;
    }
    let Some(raw) = get("expected_version") else {
        return Value::Null;
    };
    match raw.parse::<i32>() {
        Ok(n) if n >= 0 && raw == n.to_string() => Value::from(n),
        _ => Value::Null,
    }
}
