//! Native LTI NRPS memberships endpoint. Authentication and roster scope checks
//! remain in the launch worker; this adapter handles HTTP projection only.
use super::{dispatch::Worker, lti_http::uuid as valid_uuid};
use axum::{
    body::Body,
    http::{HeaderValue, header},
    response::Response,
};
use hyper::{Request, body::Incoming};
use reqwest::Url;
use serde_json::{Value, json};

const BASE_PATH: &str = "/functions/v1/learning-lti";
const MEMBERSHIP_TYPE: &str = "application/vnd.ims.lti-nrps.v2.membershipcontainer+json";

pub(super) async fn handle(
    worker: &Worker,
    base: &str,
    request: Request<Incoming>,
) -> Response<Body> {
    if request.uri().authority().is_some() || request.uri().scheme().is_some() {
        return super::lti_http::json(404, json!({"error":"not_found"}));
    }
    let path = request.uri().path();
    let Some(deployment) = path.strip_prefix("/functions/v1/learning-lti/memberships/") else {
        return super::lti_http::json(404, json!({"error":"not_found"}));
    };
    if !valid_uuid(deployment) {
        return super::lti_http::json(404, json!({"error":"not_found"}));
    }
    if request.method() != hyper::Method::GET {
        return super::lti_http::json(405, json!({"error":"method_not_allowed"}));
    }
    let Some(mut canonical) = endpoint(base, deployment) else {
        return super::lti_http::json(503, json!({"error":"service_unavailable"}));
    };
    let Some(credential) = super::lti_http::token(request.headers()) else {
        return unauthorized();
    };
    let query = request.uri().query().unwrap_or_default();
    let pairs = form_urlencoded::parse(query.as_bytes())
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect::<Vec<_>>();
    let input = json!({"query":pairs});
    let Ok(input) = serde_json::to_vec(&input) else {
        return super::lti_http::json(503, json!({"error":"service_unavailable"}));
    };
    let parsed = match worker.call("roster_input", &input).await {
        Ok(Value::Null) => return super::lti_http::json(400, json!({"error":"invalid_request"})),
        Ok(value) => value,
        Err(_) => return super::lti_http::json(503, json!({"error":"service_unavailable"})),
    };
    let Some(fields) = valid_roster_input(&parsed) else {
        return super::lti_http::json(503, json!({"error":"service_unavailable"}));
    };
    let body = json!({
        "p_deployment":deployment,
        "p_token":credential,
        "p_role":fields.role,
        "p_after":fields.after,
        "p_limit":fields.limit,
        "p_link":fields.rlid,
        "p_page":true
    });
    let Ok(body) = serde_json::to_vec(&body) else {
        return super::lti_http::json(503, json!({"error":"service_unavailable"}));
    };
    let roster = match worker.call("lti_resource_memberships", &body).await {
        Ok(Value::Null) => {
            return super::lti_http::json(403, json!({"error":"invalid_resource_link"}));
        }
        Ok(value) => value,
        Err("42501") => return unauthorized(),
        Err("22023") => return super::lti_http::json(400, json!({"error":"invalid_request"})),
        Err(_) => return super::lti_http::json(503, json!({"error":"service_unavailable"})),
    };
    let Some(roster) = roster.as_object() else {
        return super::lti_http::json(503, json!({"error":"service_unavailable"}));
    };
    let Some(context_id) = roster.get("context_id").and_then(Value::as_str) else {
        return super::lti_http::json(503, json!({"error":"service_unavailable"}));
    };
    let Some(members) = roster.get("members").and_then(Value::as_array) else {
        return super::lti_http::json(503, json!({"error":"service_unavailable"}));
    };
    let limit = fields.limit;
    let cursor = roster.get("next_after");
    if members.len() > limit
        || cursor.is_none()
        || cursor.is_some_and(|value| {
            !value.is_null()
                && (!value.as_str().is_some_and(valid_uuid)
                    || members.len() != limit
                    || value.as_str()
                        != members
                            .last()
                            .and_then(|member| member.get("user_id"))
                            .and_then(Value::as_str))
        })
        || (fields.rlid.is_some()
            && !roster
                .get("message")
                .is_some_and(|message| message.as_array().is_some_and(|array| array.len() == 1)))
    {
        return super::lti_http::json(503, json!({"error":"service_unavailable"}));
    }

    if let Some(role) = fields.role_name {
        canonical.query_pairs_mut().append_pair("role", role);
    }
    if let Some(rlid) = fields.rlid {
        canonical.query_pairs_mut().append_pair("rlid", rlid);
    }
    let mut headers = axum::http::HeaderMap::new();
    let Ok(content_type) = HeaderValue::from_str(MEMBERSHIP_TYPE) else {
        return super::lti_http::json(503, json!({"error":"service_unavailable"}));
    };
    headers.insert(header::CONTENT_TYPE, content_type);
    if let Some(after) = cursor.and_then(Value::as_str) {
        let mut next = canonical.clone();
        next.query_pairs_mut()
            .append_pair("limit", &limit.to_string())
            .append_pair("after", after);
        let Ok(link) = HeaderValue::from_str(&format!("<{}>; rel=\"next\"", next.as_str())) else {
            return super::lti_http::json(503, json!({"error":"service_unavailable"}));
        };
        headers.insert(header::LINK, link);
    }
    let members = if fields.rlid.is_some() {
        let Some(message) = roster.get("message") else {
            return super::lti_http::json(503, json!({"error":"service_unavailable"}));
        };
        members
            .iter()
            .map(|member| {
                let mut projected = member.clone();
                projected["message"] = message.clone();
                projected
            })
            .collect::<Vec<_>>()
    } else {
        members.clone()
    };
    let body = json!({"id":canonical.as_str(),"context":{"id":context_id},"members":members});
    let mut response = super::lti_http::json(200, body);
    for (name, value) in headers {
        if let Some(name) = name {
            response.headers_mut().insert(name, value);
        }
    }
    response
}

struct RosterInput<'a> {
    role_name: Option<&'a str>,
    role: Option<&'a str>,
    after: Option<&'a str>,
    limit: usize,
    rlid: Option<&'a str>,
}

fn valid_roster_input(value: &Value) -> Option<RosterInput<'_>> {
    let object = value.as_object()?;
    if object.len() != 5 {
        return None;
    }
    let optional = |key| match object.get(key)? {
        Value::Null => Some(None),
        Value::String(value) => Some(Some(value.as_str())),
        _ => None,
    };
    let role_name = optional("roleName")?;
    let role = optional("role")?;
    let after = optional("after")?;
    let rlid = optional("rlid")?;
    let limit = object.get("limit")?.as_u64()?.try_into().ok()?;
    if role_name.is_some_and(|value| value.len() > 500)
        || role.is_some_and(|value| !matches!(value, "Instructor" | "Learner"))
        || after.is_some_and(|value| !valid_uuid(value))
        || rlid.is_some_and(|value| !valid_uuid(value))
        || !(1..=200).contains(&limit)
    {
        return None;
    }
    Some(RosterInput {
        role_name,
        role,
        after,
        limit,
        rlid,
    })
}

fn endpoint(base: &str, deployment: &str) -> Option<Url> {
    let mut url = Url::parse(base).ok()?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.path().ends_with(BASE_PATH)
    {
        return None;
    }
    let path = format!(
        "{}/memberships/{deployment}",
        url.path().trim_end_matches('/')
    );
    url.set_path(&path);
    url.set_query(None);
    url.set_fragment(None);
    Some(url)
}

fn unauthorized() -> Response<Body> {
    let mut response = super::lti_http::json(401, json!({"error":"invalid_token"}));
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}
