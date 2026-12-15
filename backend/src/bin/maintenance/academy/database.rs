use serde_json::{Value, json};

pub(super) fn plan(input: &Value) -> Result<Value, &'static str> {
    if input.get("mode").and_then(Value::as_str) != Some("database") {
        return Err("academy_database_runtime_path");
    }
    let root = input
        .get("root")
        .and_then(Value::as_str)
        .ok_or("academy_database_runtime_path")?;
    if !root.starts_with('/')
        || root == "/"
        || root.contains("//")
        || root.ends_with('/')
        || root.split('/').any(|p| p == "." || p == "..")
    {
        return Err("academy_database_runtime_path");
    }
    let expected = input
        .get("expected")
        .ok_or("academy_database_runtime_release_mismatch")?;
    let id = expected
        .get("installation_id")
        .and_then(Value::as_str)
        .ok_or("academy_database_runtime_release_mismatch")?;
    let edition = expected
        .get("edition")
        .and_then(Value::as_str)
        .ok_or("academy_database_runtime_release_mismatch")?;
    let release = expected
        .get("release_commit")
        .and_then(Value::as_str)
        .ok_or("academy_database_runtime_release_mismatch")?;
    let project = format!("academy-{}", id.replace('-', ""));
    let identity = input
        .get("identity")
        .ok_or("academy_database_runtime_release_mismatch")?;
    let receipt = input
        .get("receipt")
        .ok_or("academy_database_runtime_release_mismatch")?;
    let runtime = input
        .get("runtime")
        .ok_or("academy_database_runtime_release_mismatch")?;
    let browser = format!("{root}/browser");
    let data = format!("{root}/data");
    let matches = identity["version"] == 1
        && identity["installation_id"] == id
        && identity["edition"] == edition
        && identity["compose_project"] == project
        && identity["browser_directory"] == browser
        && identity["data_directory"] == data
        && runtime["COMPOSE_PROJECT_NAME"] == project
        && runtime["ACADEMY_INSTALLATION_ID"] == id
        && runtime["ACADEMY_EDITION"] == edition
        && runtime["PORTAL_BACKEND_NETWORK"] == format!("{project}-backend")
        && runtime["PORTAL_DATA_DIR"] == data
        && runtime["PORTAL_WWW_DIR"] == browser
        && runtime["POSTGRES_DB"] == "postgres"
        && receipt["version"] == 1
        && receipt["state"] == "browser-staged"
        && receipt["release"]["installation_id"] == id
        && receipt["release"]["edition"] == edition
        && receipt["release"]["source_revision"] == release;
    if !matches {
        return Err("academy_database_runtime_release_mismatch");
    }
    Ok(json!({"project":project}))
}
