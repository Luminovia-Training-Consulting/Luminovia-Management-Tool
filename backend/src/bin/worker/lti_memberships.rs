//! Native LTI NRPS memberships endpoint. Authentication and roster scope checks
//! remain in the launch worker; this adapter handles HTTP projection only.
use super::{dispatch::Worker, uuid as valid_uuid};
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
    let Some(fields) =
        luminovia_backend::invoice_repository::launch_worker::parse_roster_query(&pairs)
    else {
        return super::lti_http::json(400, json!({"error":"invalid_request"}));
    };
    let request = luminovia_backend::invoice_repository::launch_worker::ResourceMemberships {
        deployment: deployment.to_owned(),
        token: credential.to_owned(),
        role: fields.role.map(str::to_owned),
        after: fields.after.map(str::to_owned),
        limit: fields.limit,
        link: fields.rlid.map(str::to_owned),
    };
    let roster = match worker.resource_memberships(request).await {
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
    let limit = fields.limit as usize;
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

#[cfg(test)]
mod tests {
    use super::{BASE_PATH, endpoint, unauthorized};
    use axum::body::to_bytes;

    #[test]
    fn membership_endpoint_requires_trusted_https_base() {
        let id = "123e4567-e89b-12d3-a456-426614174000";
        assert_eq!(
            endpoint(&format!("https://lms.example{BASE_PATH}"), id)
                .unwrap()
                .as_str(),
            format!("https://lms.example{BASE_PATH}/memberships/{id}")
        );
        assert!(endpoint(&format!("http://lms.example{BASE_PATH}"), id).is_none());
        assert!(endpoint(&format!("https://user@lms.example{BASE_PATH}"), id).is_none());
        assert!(endpoint("https://lms.example/elsewhere", id).is_none());
    }

    #[tokio::test]
    async fn missing_or_noncanonical_bearer_gets_legacy_invalid_token_challenge() {
        let response = unauthorized();
        assert_eq!(response.status(), 401);
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"],
            "invalid_token"
        );
    }
}
