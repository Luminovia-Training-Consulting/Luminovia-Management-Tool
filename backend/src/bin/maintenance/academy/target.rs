use serde_json::{Value, json};
use std::ffi::OsString;

pub(super) fn plan(input: &Value) -> Result<Value, &'static str> {
    let install = match input["mode"].as_str() {
        Some("database") => return super::database::plan(input),
        Some("host") => false,
        Some("install") => true,
        _ => return Err("academy_plan_invalid"),
    };
    let invalid = "academy_install_runtime_mismatch";
    let root = input["root"].as_str().ok_or("academy_runtime_path")?;
    let config = &input["config"];
    let identity = &input["identity"];
    let runtime = &input["runtime"];
    if install {
        if identity["version"] != 1
            || identity["browser_directory"] != format!("{root}/browser")
            || identity["data_directory"] != format!("{root}/data")
            || identity["backup_directory"] != format!("{root}/backups")
        {
            return Err("academy_install_runtime_identity");
        }
        for key in [
            "installation_id",
            "edition",
            "portal_origin",
            "api_base_url",
            "compose_project",
            "backend_network",
            "data_directory",
            "backup_directory",
        ] {
            if config[key].as_str().is_none() || config[key] != identity[key] {
                return Err("academy_install_target_mismatch");
            }
        }
    } else {
        let args = [
            root,
            input["portal_origin"].as_str().ok_or(invalid)?,
            input["installation_id"].as_str().ok_or(invalid)?,
            input["edition"].as_str().ok_or(invalid)?,
        ]
        .map(OsString::from);
        let expected = super::describe(&args)?;
        let api = config["api_base_url"].as_str().ok_or(invalid)?;
        if api.strip_suffix('/').unwrap_or(api) != expected.api_base_url
            || serde_json::to_value(expected).map_err(|_| invalid)? != *identity
            || [
                "compose_project",
                "backend_network",
                "data_directory",
                "backup_directory",
            ]
            .iter()
            .any(|key| config[*key] != identity[*key])
        {
            return Err(invalid);
        }
    }
    let origin = identity["portal_origin"].as_str().ok_or(invalid)?;
    let url = reqwest::Url::parse(origin).map_err(|_| invalid)?;
    let project = identity["compose_project"].as_str().ok_or(invalid)?;
    let api = identity["api_base_url"].as_str().ok_or(invalid)?;
    let publishable = input["publishable"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or(invalid)?;
    if runtime["PORTAL_DOMAIN"] != url.host_str().ok_or(invalid)?
        || runtime["SUPABASE_PUBLISHABLE_KEY"] != publishable
        || (install
            && (runtime["GLOBAL_S3_BUCKET"] != format!("{project}-files")
                || runtime["STORAGE_TENANT_ID"] != project
                || runtime["SITE_URL"] != origin
                || runtime["API_EXTERNAL_URL"] != format!("{api}/auth/v1")))
    {
        return Err(invalid);
    }
    for (name, key) in [
        ("ACADEMY_INSTALLATION_ID", "installation_id"),
        ("ACADEMY_EDITION", "edition"),
        ("COMPOSE_PROJECT_NAME", "compose_project"),
        ("PORTAL_BACKEND_NETWORK", "backend_network"),
        ("PORTAL_DATA_DIR", "data_directory"),
        ("PORTAL_WWW_DIR", "browser_directory"),
        ("PORTAL_APP_ORIGIN", "portal_origin"),
        ("SUPABASE_PUBLIC_URL", "api_base_url"),
    ] {
        if identity[key].as_str().is_none_or(str::is_empty) || runtime[name] != identity[key] {
            return Err(invalid);
        }
    }
    Ok(json!({"ok":true}))
}
