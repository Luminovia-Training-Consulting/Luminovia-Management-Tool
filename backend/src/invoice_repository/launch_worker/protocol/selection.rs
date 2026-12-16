use serde_json::{Map, Value, json};

pub(super) fn project(input: &Value) -> Option<Value> {
    let items = input.as_array()?;
    if items.len() > 1 {
        return None;
    }
    let Some(item) = items.first() else {
        return Some(Value::Null);
    };
    if item.get("type")?.as_str()? != "ltiResourceLink"
        || super::bounded(item.get("title")?, 160).is_none()
        || super::bounded(item.get("url")?, 1500).is_none()
    {
        return None;
    }
    let raw_url = item.get("url")?.as_str()?;
    super::https(item.get("url")?)?;
    let empty = Map::new();
    let custom_map = match item.get("custom") {
        None => &empty,
        Some(v) => v.as_object()?,
    };
    if serde_json::to_string(custom_map)
        .ok()?
        .encode_utf16()
        .count()
        > 4096
        || custom_map.iter().any(|(key, value)| {
            key.is_empty()
                || key.len() > 80
                || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || value
                    .as_str()
                    .is_none_or(|s| !s.is_empty() && super::bounded(value, 512).is_none())
        })
    {
        return None;
    }
    let mut result = json!({
        "title": item.get("title")?,
        "url": raw_url,
        "custom": custom_map,
    });
    if let Some(line_item) = item.get("lineItem") {
        let line = line_item.as_object()?;
        let maximum = line.get("scoreMaximum")?.as_f64()?;
        if !maximum.is_finite() || !(0.000001..=1_000_000_000_000.0).contains(&maximum) {
            return None;
        }
        for key in ["label", "resourceId", "tag"] {
            if let Some(value) = line.get(key) {
                let text = super::bounded(value, if key == "label" { 300 } else { 500 })?;
                if text.trim().is_empty() {
                    return None;
                }
            }
        }
        if line.get("gradesReleased").is_some_and(|v| !v.is_boolean()) {
            return None;
        }
        let mut projected = Map::new();
        for key in [
            "label",
            "scoreMaximum",
            "resourceId",
            "tag",
            "gradesReleased",
        ] {
            if let Some(value) = line.get(key) {
                projected.insert(key.to_owned(), value.clone());
            }
        }
        result["lineItem"] = Value::Object(projected);
    }
    Some(result)
}

/// The gateway verifies the tool signature first and supplies the registered
/// deployment independently. Only the binding and selected resource cross IPC.
pub(super) fn response(input: &Value) -> Option<Value> {
    let registration = input["registration"].as_str().filter(|s| !s.is_empty());
    let data = input["data"].as_str().filter(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    });
    if input["message"] != "LtiDeepLinkingResponse"
        || input["version"] != "1.3.0"
        || registration.is_none()
        || registration != input["deployment"].as_str()
        || data.is_none()
    {
        return Some(json!({"authorized": false}));
    }
    let item = project(&input["items"])?;
    Some(json!({"authorized": true, "data": data?, "item": item}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn valid_item() -> Value {
        json!({"type":"ltiResourceLink","title":"Practice","url":"https://tool.example.invalid/item","custom":{"unit":"2"}})
    }
    #[test]
    fn deep_link_selection_projects_only_one_safe_resource_link() {
        let item = valid_item();
        assert_eq!(
            project(&json!([item.clone()])),
            Some(
                json!({"title":"Practice","url":"https://tool.example.invalid/item","custom":{"unit":"2"}})
            )
        );
        assert_eq!(project(&json!([])), Some(Value::Null));
        assert_eq!(project(&json!([item.clone(), item])), None);
        assert_eq!(project(&json!([{"type":"html","html":"x"}])), None);
        assert_eq!(
            project(
                &json!([{"type":"ltiResourceLink","title":"x","url":"http://tool.example.invalid"}])
            ),
            None
        );
    }
    #[test]
    fn deep_link_ags_metadata_requires_valid_maximum_and_fields() {
        let mut item = valid_item();
        item["lineItem"] = json!({"label":"Assignment","scoreMaximum":12.5,"resourceId":"worksheet","tag":"practice","gradesReleased":true});
        assert_eq!(
            project(&json!([item.clone()])).unwrap()["lineItem"],
            item["lineItem"]
        );
        for line in [
            json!({"label":"x","scoreMaximum":0}),
            json!({"label":" ","scoreMaximum":1}),
            json!({"scoreMaximum":1,"gradesReleased":"yes"}),
        ] {
            let mut bad = valid_item();
            bad["lineItem"] = line;
            assert_eq!(project(&json!([bad])), None);
        }
    }
    #[test]
    fn return_claims_bind_registration_deployment_and_nonce() {
        let base = json!({"registration":"deployment-1","deployment":"deployment-1","message":"LtiDeepLinkingResponse","version":"1.3.0","data":"a".repeat(64),"items":[]});
        assert_eq!(
            response(&base),
            Some(json!({"authorized":true,"data":"a".repeat(64),"item":null}))
        );
        for (key, value) in [
            ("deployment", json!("other")),
            ("version", json!("1.2.0")),
            ("message", json!("launch")),
            ("data", json!("A".repeat(64))),
        ] {
            let mut bad = base.clone();
            bad[key] = value;
            assert_eq!(response(&bad), Some(json!({"authorized":false})));
        }
    }
}
