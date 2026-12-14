use serde_json::{Value, json};

fn brand_valid(value: &Value) -> bool {
    let Some(brand) = value.as_object() else {
        return false;
    };
    let (Some(version), Some(name), Some(short), Some(color)) = (
        brand.get("version").and_then(Value::as_f64),
        brand.get("name").and_then(Value::as_str),
        brand.get("short_name").and_then(Value::as_str),
        brand.get("theme_color").and_then(Value::as_str),
    ) else {
        return false;
    };
    version.is_finite()
        && version.fract() == 0.0
        && version > 0.0
        && version <= i32::MAX as f64
        && !name.is_empty()
        && name.encode_utf16().count() <= 144
        && !short.is_empty()
        && short.encode_utf16().count() <= 40
        && color.len() == 7
        && color.starts_with('#')
        && color.as_bytes()[1..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
}
fn first<'a>(query: &'a [Value], name: &str) -> Option<&'a str> {
    query.iter().find_map(|pair| {
        let pair = pair.as_array()?;
        (pair.len() == 2 && pair[0].as_str() == Some(name))
            .then(|| pair[1].as_str())
            .flatten()
    })
}
fn variant(value: &str) -> bool {
    matches!(value, "icon_192" | "icon_512" | "maskable_512")
}

/// Project the query and optional authorized brand facts needed for one public PWA asset.
pub fn academy_public_asset(body: &[u8]) -> Value {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Value::Null;
    };
    let Some(input) = value.as_object() else {
        return Value::Null;
    };
    if input.keys().any(|key| key != "query" && key != "brand") {
        return Value::Null;
    }
    let Some(query) = input.get("query").and_then(Value::as_array) else {
        return Value::Null;
    };
    if query.iter().any(|pair| {
        pair.as_array()
            .is_none_or(|v| v.len() != 2 || v[0].as_str().is_none() || v[1].as_str().is_none())
    }) {
        return Value::Null;
    }
    let Some(mode) = first(query, "mode") else {
        return Value::Null;
    };
    if mode == "academy-pwa-manifest" {
        let Some(brand) = input.get("brand") else {
            return Value::Null;
        };
        if query.len() != 1 || !brand_valid(brand) {
            return Value::Null;
        }
        let version = brand["version"].as_f64().unwrap() as i64;
        let name = brand["name"].as_str().unwrap();
        let short = brand["short_name"].as_str().unwrap();
        let color = brand["theme_color"].as_str().unwrap();
        return json!({"manifest":{
            "id":"/","start_url":"/","scope":"/","display":"standalone",
            "name":name,"short_name":short,"description":name,"theme_color":color,"background_color":"#f8f5ee",
            "icons":[
                {"sizes":"192x192","type":"image/png","src":format!("/backend/functions/v1/files?mode=academy-pwa-image&variant=icon_192&version={version}")},
                {"sizes":"512x512","type":"image/png","src":format!("/backend/functions/v1/files?mode=academy-pwa-image&variant=icon_512&version={version}")},
                {"sizes":"512x512","purpose":"maskable","type":"image/png","src":format!("/backend/functions/v1/files?mode=academy-pwa-image&variant=maskable_512&version={version}")},
            ],
        }});
    }
    if mode != "academy-pwa-image" {
        return Value::Null;
    }
    let Some(asset) = first(query, "variant").filter(|v| variant(v)) else {
        return Value::Null;
    };
    let revision = first(query, "version");
    if query.len() != if revision.is_some() { 3 } else { 2 } {
        return Value::Null;
    }
    let version = match revision {
        None => Value::Null,
        Some(raw) => {
            if raw.is_empty()
                || raw.len() > 10
                || raw.starts_with('0')
                || !raw.bytes().all(|b| b.is_ascii_digit())
            {
                return Value::Null;
            }
            let Ok(number) = raw.parse::<i64>() else {
                return Value::Null;
            };
            if number > i32::MAX as i64 {
                return Value::Null;
            }
            json!(number)
        }
    };
    json!({"variant":asset,"version":version})
}
