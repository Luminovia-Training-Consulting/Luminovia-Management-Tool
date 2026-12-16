use serde_json::{Value, json};

/// Evaluate the final health decision from the already collected runtime facts.
pub(super) fn evaluate(input: &Value) -> Option<Value> {
    let services = input.get("services")?.as_object()?;
    let topology = input.get("topology")?.as_str()?;
    let staged_licence = input.get("staged_licence")?.as_str()?;
    let licence_status = input.get("licence_status")?.as_str()?;
    let database = input.get("database")?;
    let quotas = input.get("quotas")?;
    let backup = input.get("backup")?;

    let native = crate::academy_registry::runtime_profile::native(input)?;
    if native
        && (services.contains_key("functions")
            || services.contains_key("notification-mail")
            || input["legacy_facts"] != false
            || staged_licence != "matched")
    {
        return None;
    }
    let file_validation =
        if native || services.get("functions").and_then(Value::as_str) == Some("healthy") {
            "format-only"
        } else {
            "unverified"
        };
    let private_ok = super::topology::PRIVATE
        .iter()
        .filter(|name| !native || **name != "functions")
        .all(|name| services.get(*name).and_then(Value::as_str) == Some("healthy"));
    let ingress = super::topology::INGRESS;
    let ingress_ok = ingress.iter().all(|name| !services.contains_key(*name))
        || ingress
            .iter()
            .all(|name| services.get(*name).and_then(Value::as_str) == Some("running"));
    let healthy = matches!(staged_licence, "matched" | "legacy_metadata")
        && licence_status == "active"
        && database.get("state").and_then(Value::as_str) == Some("verified")
        && database.get("course_access").and_then(Value::as_str) == Some("active")
        && quotas.pointer("/seats/state").and_then(Value::as_str) == Some("available")
        && quotas.pointer("/storage/state").and_then(Value::as_str) == Some("available")
        && file_validation == "format-only"
        && backup.get("state").and_then(Value::as_str) == Some("fresh")
        && topology == "recognised"
        && private_ok
        && ingress_ok;
    let mut result = json!({"status": if healthy {"healthy"} else {"degraded"}, "file_validation": file_validation});
    if native {
        result["runtime_schema"] = json!(5);
    }
    Some(result)
}
