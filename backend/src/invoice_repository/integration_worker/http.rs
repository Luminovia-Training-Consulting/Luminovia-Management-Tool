use super::{integration_course_index, integration_course_operation};
use crate::{
    company_integration::{self, Method, Operation, QueryPair, RouteDecision, ValidatedRequest},
    invoice_repository::ReadError,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub method: String,
    pub path: String,
    pub origin: bool,
    pub authorization: String,
    pub search: String,
    pub content_type: String,
    pub body: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enrolment {
    course_id: String,
    participant_id: String,
}

fn response(status: u16, error: &str) -> Value {
    json!({"status":status,"body":{"error":error}})
}
fn bearer(value: &str) -> Option<(String, String)> {
    let token = value.strip_prefix("Bearer lvi_")?;
    let (id, secret) = token.split_once('_')?;
    if !company_integration::is_uuid(id)
        || secret.len() != 64
        || !secret
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    Some((
        id.to_owned(),
        format!("{:x}", Sha256::digest(secret.as_bytes())),
    ))
}
fn mapped(value: Value, operation: Operation) -> Value {
    use company_integration::ResultStatus;
    let status = match value["status"].as_str() {
        Some("denied") => ResultStatus::Denied,
        Some("rate_limited") => ResultStatus::RateLimited,
        Some("invalid_request") => ResultStatus::InvalidRequest,
        Some("not_found") => ResultStatus::NotFound,
        Some("conflict") => ResultStatus::Conflict,
        Some("ok") => {
            // Keep the wire projection closed if internal records gain fields.
            let body = match operation {
                Operation::Courses => {
                    json!({"items":value["items"],"next_cursor":value["next_cursor"]})
                }
                Operation::Enrol => {
                    json!({"course_id":value["course_id"],"participant_id":value["participant_id"],"status":"enrolled"})
                }
                Operation::Report => {
                    json!({"course_id":value["course_id"],"session_count":value["session_count"],"enrolled_count":value["enrolled_count"],"completed_count":value["completed_count"]})
                }
            };
            return json!({"status":200,"body":body});
        }
        _ => ResultStatus::Outage,
    };
    let mapped = company_integration::map_result(status);
    let mut reply = response(
        mapped.http,
        mapped.error.unwrap_or("integration_unavailable"),
    );
    if let Some(wait) = mapped.retry_after {
        reply["retry_after"] = json!(wait);
    }
    reply
}

/// An authenticated key shape and validated parameters. The database still
/// checks the key digest, scope and rate budget under lock.
pub struct Prepared {
    operation: Operation,
    encoded: Vec<u8>,
}

/// Reject malformed HTTP input before reserving a connection or setting a role.
/// No credential text is retained in the prepared operation.
pub fn prepare(request: Envelope) -> Result<Prepared, Value> {
    let method = match request.method.as_str() {
        "GET" => Method::Get,
        "POST" => Method::Post,
        _ => Method::Other,
    };
    let route = company_integration::decide_route(&request.path, method, request.origin, true);
    let operation = match route {
        RouteDecision::NotFound => return Err(response(404, "not_found")),
        RouteDecision::MethodNotAllowed { allow } => {
            return Err(json!({"status":405,"body":{"error":"method_not_allowed"},"allow":allow}));
        }
        RouteDecision::BrowserOriginDenied => return Err(response(403, "browser_origin_denied")),
        RouteDecision::Authenticate(op) => op,
    };
    let Some((id, secret_hash)) = bearer(&request.authorization) else {
        return Err(response(401, "invalid_credential"));
    };

    // Keep decoded query storage alive while the validator borrows its pairs.
    let decoded: Vec<(String, String)> = form_urlencoded::parse(
        request
            .search
            .strip_prefix('?')
            .unwrap_or(&request.search)
            .as_bytes(),
    )
    .take(3)
    .map(|(k, v)| (k.into_owned(), v.into_owned()))
    .collect();
    let query: Vec<QueryPair<'_>> = decoded
        .iter()
        .map(|(name, value)| QueryPair { name, value })
        .collect();
    let mut enrolment = None;
    let fields = if operation == Operation::Enrol {
        if let Some(body) = request.body.as_deref() {
            enrolment = serde_json::from_str::<Enrolment>(body).ok();
        }
        enrolment.as_ref().map(|v| {
            vec![
                ("course_id", v.course_id.as_str()),
                ("participant_id", v.participant_id.as_str()),
            ]
        })
    } else {
        None
    };
    let validated = match company_integration::validate_request(
        operation,
        &query,
        company_integration::has_nonempty_search(&request.search),
        Some(&request.content_type),
        request.body.as_ref().map_or(0, String::len),
        None,
        fields.as_deref(),
    ) {
        Ok(v) => v,
        Err(company_integration::RequestError::InvalidQuery) => {
            return Err(response(400, "invalid_query"));
        }
        Err(company_integration::RequestError::InvalidRequest) => {
            return Err(response(400, "invalid_request"));
        }
    };
    let payload = match validated {
        ValidatedRequest::Courses { limit, after } => {
            json!({"p_id":id,"p_secret_hash":secret_hash,"p_limit":limit,"p_after":after})
        }
        ValidatedRequest::Enrol {
            course_id,
            participant_id,
        } => {
            json!({"p_id":id,"p_secret_hash":secret_hash,"p_action":"enrol","p_course_id":course_id,"p_participant_id":participant_id})
        }
        ValidatedRequest::Report { course_id } => {
            json!({"p_id":id,"p_secret_hash":secret_hash,"p_action":"report","p_course_id":course_id,"p_participant_id":null})
        }
    };
    Ok(Prepared {
        operation,
        encoded: payload.to_string().into_bytes(),
    })
}

pub async fn execute(
    tx: &mut Transaction<'_, Postgres>,
    tenant: &str,
    prepared: Prepared,
) -> Result<Value, ReadError> {
    let Prepared { operation, encoded } = prepared;
    let result = match operation {
        Operation::Courses => integration_course_index(tx, tenant, &encoded).await,
        Operation::Enrol | Operation::Report => {
            integration_course_operation(tx, tenant, &encoded).await
        }
    };
    // Propagate storage failures so the dispatcher rolls back the transaction.
    Ok(mapped(result?, operation))
}
