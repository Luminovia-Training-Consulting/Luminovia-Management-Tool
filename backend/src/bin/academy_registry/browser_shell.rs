use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn validate(
    files: &BTreeMap<&str, &[u8]>,
    brand: &Value,
    current_version: &str,
) -> Result<Value, &'static str> {
    let index = std::str::from_utf8(
        files
            .get("index.html")
            .ok_or("Required customer browser files are missing.")?,
    )
    .map_err(|_| "Required customer browser files are missing.")?;
    let api_bytes = files
        .get("api/openapi.json")
        .ok_or("Required customer browser files are missing.")?;
    let pwa_bytes = files
        .get("manifest.webmanifest")
        .ok_or("Required customer browser files are missing.")?;
    let worker_bytes = files
        .get("sw.js")
        .ok_or("Required customer browser files are missing.")?;
    let api: Value = serde_json::from_slice(api_bytes)
        .map_err(|_| "Customer API differs from the reviewed course profile.")?;
    let pwa: Value = serde_json::from_slice(pwa_bytes)
        .map_err(|_| "The PWA manifest does not match the specified academy.")?;
    let worker = std::str::from_utf8(worker_bytes)
        .map_err(|_| "The PWA cache does not pass edition preflight.")?;
    let name = brand["name"]
        .as_str()
        .ok_or("Browser title, locale, theme or icons do not match the specified academy.")?;
    let lang = brand["defaultLanguage"]
        .as_str()
        .ok_or("Browser title, locale, theme or icons do not match the specified academy.")?;
    let color = brand["themeColor"]
        .as_str()
        .ok_or("Browser title, locale, theme or icons do not match the specified academy.")?;
    let escape = name.replace('&', "&amp;").replace('"', "&quot;");
    let mut js = false;
    for (pos, _) in index.match_indices("\"/assets/") {
        let before = &index[..pos];
        if !before.ends_with("src=") && !before.ends_with("href=") {
            continue;
        }
        let Some((path, _)) = index[pos + 2..].split_once('"') else {
            continue;
        };
        if !files.contains_key(path) {
            return Err("The browser entry point references missing runtime assets.");
        }
        js |= path.ends_with(".js");
    }
    if !js {
        return Err("The browser entry point references missing runtime assets.");
    }
    if !index.contains(&format!("<title>{escape}</title>"))
        || !index.contains(&format!("lang=\"{lang}\""))
        || !index.contains(&format!("content=\"{color}\""))
        || !index.contains("href=\"/icons/icon-192.png\"")
        || !index.contains("href=\"/icons/apple-touch-icon.png\"")
    {
        return Err("Browser title, locale, theme or icons do not match the specified academy.");
    }
    let expected_icons = json!([
      {"src":"/icons/icon-192.png","sizes":"192x192","type":"image/png"},
      {"src":"/icons/icon-512.png","sizes":"512x512","type":"image/png"},
      {"src":"/icons/maskable-512.png","sizes":"512x512","type":"image/png","purpose":"maskable"}
    ]);
    if pwa["name"] != brand["name"]
        || pwa["short_name"] != brand["shortName"]
        || pwa["lang"] != brand["defaultLanguage"]
        || pwa["theme_color"] != brand["themeColor"]
        || pwa["start_url"] != "/"
        || pwa["scope"] != "/"
        || pwa["icons"] != expected_icons
    {
        return Err("The PWA manifest does not match the specified academy.");
    }
    if api["x-portal-installation"]
        != json!({"installation_id":brand["installationId"],"edition":brand["edition"],"customer_ready":false})
    {
        return Err("The API installation identity is missing or mismatched.");
    }
    if api.pointer("/info/version").and_then(Value::as_str) == Some(current_version)
        && worker.split(['"', '\'']).any(|s| {
            matches!(
                s.strip_prefix('/').unwrap_or(s),
                "manifest.webmanifest" | "icons/apple-touch-icon.png"
            )
        })
    {
        return Err("The PWA cache cannot contain runtime-managed branding assets.");
    }
    if !worker.contains("brand/academy-logo.png")
        || !worker.contains("icons/icon-512.png")
        || !worker.contains("push-sw.js")
        || worker.contains("luminovia-logo")
    {
        return Err("The PWA cache does not pass edition preflight.");
    }
    Ok(api)
}
