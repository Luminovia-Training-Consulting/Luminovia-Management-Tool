use luminovia_backend::lti_ags::AGS_SCOPES;
use serde_json::{Value, json};

const NRPS_SCOPE: &str =
    "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
const NRPS_CLAIM: &str = "https://purl.imsglobal.org/spec/lti-nrps/claim/namesroleservice";
const AGS_CLAIM: &str = "https://purl.imsglobal.org/spec/lti-ags/claim/endpoint";
const DL_CLAIM: &str = "https://purl.imsglobal.org/spec/lti-dl/claim/deep_linking_settings";
const ROOT: &str = "/functions/v1/learning-lti";

pub(super) fn project(base: &str, launch: &Value) -> Result<Value, ()> {
    let endpoint = reqwest::Url::parse(base).map_err(|_| ())?;
    if endpoint.scheme() != "https"
        || !endpoint.username().is_empty()
        || endpoint.password().is_some()
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
        || !endpoint.path().ends_with(ROOT)
    {
        return Err(());
    }
    let id = launch["id"]
        .as_str()
        .filter(|value| super::lti_http::uuid(value))
        .ok_or(())?;
    let collection = format!("/ags/{id}/lineitems");
    let mut claims = serde_json::Map::new();

    if !launch["deep_link_data"].is_string() {
        let projection = &launch["service_claims"];
        let roster = projection["roster"].as_bool().ok_or(())?;
        let registration_scopes = launch
            .get("registration_scopes")
            .map(scope_list)
            .transpose()?;
        let ags = projection.get("ags");
        if let Some(ags) = ags.filter(|value| !value.is_null()) {
            let scopes = ags["scope"].as_array().ok_or(())?;
            if launch["ags_enabled"] != true
                || ags["lineitems"].as_str() != Some(collection.as_str())
                || scopes.is_empty()
                || scopes.iter().any(|scope| {
                    let Some(scope) = scope.as_str() else {
                        return true;
                    };
                    !AGS_SCOPES.contains(&scope)
                        || registration_scopes
                            .as_ref()
                            .is_some_and(|registered| !registered.iter().any(|v| v == scope))
                })
            {
                return Err(());
            }
            let mut ags_claim = json!({
                "scope": scopes,
                "lineitems": format!("{}{collection}", endpoint.as_str().trim_end_matches('/')),
            });
            if let Some(lineitem) = ags.get("lineitem") {
                let expected = launch["ags_lineitem"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or(())?;
                if lineitem.as_str() != Some(format!("{collection}/{expected}").as_str()) {
                    return Err(());
                }
                ags_claim["lineitem"] = json!(format!(
                    "{}{collection}/{expected}",
                    endpoint.as_str().trim_end_matches('/')
                ));
            }
            claims.insert(AGS_CLAIM.to_owned(), ags_claim);
        }
        if roster
            && launch["nrps_enabled"] == true
            && registration_scopes
                .as_ref()
                .is_none_or(|scopes| scopes.iter().any(|scope| scope == NRPS_SCOPE))
        {
            claims.insert(
                NRPS_CLAIM.to_owned(),
                json!({
                    "context_memberships_url":format!("{}/memberships/{id}", endpoint.as_str().trim_end_matches('/')),
                    "service_versions":["2.0"]
                }),
            );
        }
    }

    let deep_data = launch.get("deep_link_data");
    if let Some(data) = deep_data.filter(|value| !value.is_null()) {
        let data = data.as_str().filter(|value| !value.is_empty()).ok_or(())?;
        let policy = &launch["deep_link_settings"];
        if policy["accept_lineitem"] != (launch["ags_enabled"] == true)
            || policy["auto_create"] != false
            || policy["accept_multiple"] != false
            || policy["accept_types"] != json!(["ltiResourceLink"])
            || policy["accept_presentation_document_targets"] != json!(["window"])
        {
            return Err(());
        }
        claims.insert(
            DL_CLAIM.to_owned(),
            json!({
                "deep_link_return_url":format!("{}/deep-link-return", endpoint.as_str().trim_end_matches('/')),
                "accept_types":policy["accept_types"],
                "accept_presentation_document_targets":policy["accept_presentation_document_targets"],
                "accept_multiple":policy["accept_multiple"],
                "accept_lineitem":policy["accept_lineitem"],
                "auto_create":policy["auto_create"],
                "data":data
            }),
        );
    } else if launch.get("deep_link_settings").is_some() {
        return Err(());
    }

    Ok(Value::Object(claims))
}

fn scope_list(value: &Value) -> Result<Vec<String>, ()> {
    value
        .as_array()
        .ok_or(())?
        .iter()
        .map(|scope| scope.as_str().map(str::to_owned).ok_or(()))
        .collect()
}
