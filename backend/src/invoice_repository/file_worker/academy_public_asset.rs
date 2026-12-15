use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Brand<'a> {
    version: i64,
    name: &'a str,
    short_name: &'a str,
    theme_color: &'a str,
}

fn brand_valid(value: &Value) -> Option<Brand<'_>> {
    // Project just the four public fields. Do not copy or disclose extra metadata.
    let brand = Brand::deserialize(value).ok()?;
    if brand.version <= 0
        || brand.version > i32::MAX as i64
        || brand.name.is_empty()
        || brand.name.encode_utf16().count() > 144
        || brand.short_name.is_empty()
        || brand.short_name.encode_utf16().count() > 40
        || brand.theme_color.len() != 7
        || !brand.theme_color.starts_with('#')
        || !brand.theme_color.as_bytes()[1..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    {
        return None;
    }
    Some(brand)
}
fn first<'a>(query: &'a [(String, String)], name: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}
fn variant(value: &str) -> bool {
    matches!(value, "icon_192" | "icon_512" | "maskable_512")
}

/// Project a query and optional authorized brand facts into the stable public asset contract.
pub fn academy_public_asset_value(query: &[(String, String)], brand: Option<&Value>) -> Value {
    let Some(mode) = first(query, "mode") else {
        return Value::Null;
    };
    if mode == "academy-pwa-manifest" {
        if query.len() != 1 {
            return Value::Null;
        }
        let Some(brand) = brand.and_then(brand_valid) else {
            return Value::Null;
        };
        let version = brand.version;
        let name = brand.name;
        let short = brand.short_name;
        let color = brand.theme_color;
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
    let Some(asset) = first(query, "variant").filter(|value| variant(value)) else {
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

/// IPC adapter for callers that already supply a JSON request body.
pub fn academy_public_asset(body: &[u8]) -> Value {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        query: Vec<(String, String)>,
        brand: Option<Value>,
    }
    let Ok(input) = serde_json::from_slice::<Input>(body) else {
        return Value::Null;
    };
    academy_public_asset_value(&input.query, input.brand.as_ref())
}
