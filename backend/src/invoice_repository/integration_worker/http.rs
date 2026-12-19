use super::{Credential, course_index, course_operation};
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
    let token = crate::bearer::bearer_token(value)?.strip_prefix("lvi_")?;
    let (id, secret) = token.split_once('_')?;
    if !crate::identifiers::is_uuid_lower(id)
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

/// Only the validated request and a digest survive transport parsing.
/// The repository checks the key, scope and rate budget under lock.
pub struct Prepared {
    credential: Credential,
    command: Command,
}

impl Prepared {
    /// Returns the public PostgREST RPC name and arguments for this validated request.
    pub fn rpc_request(&self) -> (&'static str, Value) {
        match &self.command {
            Command::Courses { limit, after } => (
                "integration_course_index",
                json!({
                    "p_id": self.credential.id,
                    "p_secret_hash": self.credential.hash,
                    "p_limit": limit,
                    "p_after": after,
                }),
            ),
            Command::Enrol {
                course,
                participant,
            } => (
                "integration_course_operation",
                json!({
                    "p_id": self.credential.id,
                    "p_secret_hash": self.credential.hash,
                    "p_action": "enrol",
                    "p_course_id": course,
                    "p_participant_id": participant,
                }),
            ),
            Command::Report { course } => (
                "integration_course_operation",
                json!({
                    "p_id": self.credential.id,
                    "p_secret_hash": self.credential.hash,
                    "p_action": "report",
                    "p_course_id": course,
                    "p_participant_id": Value::Null,
                }),
            ),
        }
    }

    /// Maps the RPC JSON result to the closed HTTP response envelope.
    pub fn map_rpc_result(&self, value: Value) -> Value {
        let operation = match &self.command {
            Command::Courses { .. } => Operation::Courses,
            Command::Enrol { .. } => Operation::Enrol,
            Command::Report { .. } => Operation::Report,
        };
        mapped(value, operation)
    }
}

enum Command {
    Courses { limit: u8, after: Option<String> },
    Enrol { course: String, participant: String },
    Report { course: String },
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
    let decoded: Vec<_> = form_urlencoded::parse(
        request
            .search
            .strip_prefix('?')
            .unwrap_or(&request.search)
            .as_bytes(),
    )
    .take(3)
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
    let command = match validated {
        ValidatedRequest::Courses { limit, after } => Command::Courses {
            limit,
            after: after.map(str::to_owned),
        },
        ValidatedRequest::Enrol {
            course_id,
            participant_id,
        } => Command::Enrol {
            course: course_id.to_owned(),
            participant: participant_id.to_owned(),
        },
        ValidatedRequest::Report { course_id } => Command::Report {
            course: course_id.to_owned(),
        },
    };
    Ok(Prepared {
        credential: Credential {
            id,
            hash: secret_hash,
        },
        command,
    })
}

pub async fn execute(
    tx: &mut Transaction<'_, Postgres>,
    tenant: &str,
    prepared: Prepared,
) -> Result<Value, ReadError> {
    // Propagate storage failures so the dispatcher rolls back the transaction.
    let Prepared {
        credential,
        command,
    } = prepared;
    let (operation, result) = match command {
        Command::Courses { limit, after } => (
            Operation::Courses,
            course_index(tx, tenant, &credential, limit, after).await?,
        ),
        Command::Enrol {
            course,
            participant,
        } => (
            Operation::Enrol,
            course_operation(tx, tenant, &credential, &course, Some(&participant)).await?,
        ),
        Command::Report { course } => (
            Operation::Report,
            course_operation(tx, tenant, &credential, &course, None).await?,
        ),
    };
    Ok(mapped(result, operation))
}

#[cfg(test)]
mod legacy_parity {
    use super::*;
    const ID: &str = "00000000-0000-4000-8000-000000000001";
    const PERSON: &str = "LV-1111-2222-3333-4444-5555";
    fn request(suffix: &str) -> Envelope {
        Envelope {
            method: if suffix == "/enrolments" {
                "POST"
            } else {
                "GET"
            }
            .into(),
            path: format!("/functions/v1/company-integration{suffix}"),
            origin: false,
            authorization: format!("Bearer lvi_{ID}_{}", "f".repeat(64)),
            search: String::new(),
            content_type: "application/json".into(),
            body: None,
        }
    }
    #[test]
    fn course_index_matches_legacy_digest_and_decoded_pagination() {
        let mut input = request("");
        input.search = format!("?limit=50&after={ID}");
        let prepared = prepare(input).unwrap();
        assert_eq!(prepared.credential.id, ID);
        assert_eq!(
            prepared.credential.hash,
            "df0790f236013511e91fa4532fb7761f62320a51a3868dabf4a13fe5f53e3263"
        );
        assert!(
            matches!(prepared.command,Command::Courses {limit:50, after:Some(after)} if after==ID)
        );
    }
    #[test]
    fn enrolment_and_report_reject_ambiguous_inputs_before_dispatch() {
        let mut report = request("/participation");
        report.search = format!("?course_id={ID}&course%5fid={ID}");
        assert_eq!(
            prepare(report).err(),
            Some(response(400, "invalid_request"))
        );
        let mut enrol = request("/enrolments");
        enrol.body =
            Some(json!({"course_id":ID,"participant_id":PERSON,"status":"completed"}).to_string());
        assert_eq!(prepare(enrol).err(), Some(response(400, "invalid_request")));
        let mut invalid = request("");
        invalid.authorization.clear();
        assert_eq!(
            prepare(invalid).err(),
            Some(response(401, "invalid_credential"))
        );
        let mut browser = request("/enrolments");
        browser.origin = true;
        browser.authorization.clear();
        assert_eq!(
            prepare(browser).err(),
            Some(response(403, "browser_origin_denied"))
        );
    }
    #[test]
    fn enrolment_and_report_have_distinct_commands_and_closed_receipts() {
        let mut report = request("/participation");
        report.search = format!("?course_id={ID}");
        assert!(matches!(prepare(report).unwrap().command,Command::Report{course} if course==ID));
        let mut enrol = request("/enrolments");
        enrol.body = Some(json!({"course_id":ID,"participant_id":PERSON}).to_string());
        assert!(
            matches!(prepare(enrol).unwrap().command,Command::Enrol{course,participant} if course==ID && participant==PERSON)
        );
        let row = json!({"status":"ok","course_id":ID,"participant_id":PERSON,"session_count":3,"enrolled_count":5,"completed_count":2,"internal":"hidden"});
        assert_eq!(
            mapped(row.clone(), Operation::Report),
            json!({"status":200,"body":{"course_id":ID,"session_count":3,"enrolled_count":5,"completed_count":2}})
        );
        assert_eq!(
            mapped(row, Operation::Enrol),
            json!({"status":200,"body":{"course_id":ID,"participant_id":PERSON,"status":"enrolled"}})
        );
        assert_eq!(
            mapped(json!({"status":"rate_limited"}), Operation::Courses),
            json!({"status":429,"body":{"error":"rate_limited"},"retry_after":"60"})
        );
        assert_eq!(
            mapped(
                json!({"status":"unknown","debug":"hidden"}),
                Operation::Enrol
            ),
            response(503, "integration_unavailable")
        );
    }
}
