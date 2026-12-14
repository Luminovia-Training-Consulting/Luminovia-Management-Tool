//! Wire adapter for authenticated accounts service requests only.
use super::*;
use serde::Deserialize;

pub const IDENTITY_WORKER_ROUTES: &[&str] = &[
    "/rest/v1/rpc/complete_account_creation",
    "/rest/v1/rpc/complete_account_invitation",
    "/rest/v1/rpc/complete_invitation",
    "/rest/v1/rpc/complete_invitation_delivery_failure",
    "/rest/v1/rpc/finish_academy_account",
    "/rest/v1/rpc/academy_reject_invitation_delivery",
    "/rest/v1/rpc/claim_company_participant_invitation",
    "/rest/v1/rpc/finish_company_participant_invitation",
    "/rest/v1/rpc/reserve_academy_company_invitation",
];

// An explicit null is legal during compensation. Missing fields are not.
fn nullable<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Creation {
    p_creation_id: String,
    #[serde(deserialize_with = "nullable")]
    p_user_id: Option<String>,
    p_success: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invitation {
    p_invitation_id: String,
    #[serde(deserialize_with = "nullable")]
    p_user_id: Option<String>,
    p_display_name: String,
    p_success: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rejection {
    p_invitation_id: String,
    p_definite_rejection: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Academy {
    p_creation_id: String,
    #[serde(deserialize_with = "nullable")]
    p_user_id: Option<String>,
    p_decision: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reject {
    p_creation_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Finish {
    p_request_id: String,
    p_success: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reserve {
    p_creator: String,
    p_request_id: String,
    p_email: String,
    p_display_name: String,
    p_course_id: String,
}

pub async fn execute(
    tx: &mut Tx<'_>,
    installation: &str,
    path: &str,
    body: &[u8],
) -> Result<Value> {
    if body.len() > 8192 {
        return Err(ReadError::TooLarge);
    }
    use super::super::arguments;
    match path {
        "/rest/v1/rpc/complete_account_creation" => {
            let p: Creation = arguments(body).ok_or(BAD)?;
            complete_account_creation(
                tx,
                installation,
                &p.p_creation_id,
                p.p_user_id.as_deref(),
                p.p_success,
            )
            .await?;
        }
        "/rest/v1/rpc/complete_account_invitation" | "/rest/v1/rpc/complete_invitation" => {
            let p: Invitation = arguments(body).ok_or(BAD)?;
            if p.p_display_name.contains('\0') {
                return Err(BAD);
            }
            complete_account_invitation(
                tx,
                installation,
                &p.p_invitation_id,
                p.p_user_id.as_deref(),
                Some(&p.p_display_name),
                p.p_success,
            )
            .await?;
        }
        "/rest/v1/rpc/complete_invitation_delivery_failure" => {
            let p: Rejection = arguments(body).ok_or(BAD)?;
            complete_invitation_delivery_failure(
                tx,
                installation,
                &p.p_invitation_id,
                p.p_definite_rejection,
            )
            .await?;
        }
        "/rest/v1/rpc/finish_academy_account" => {
            let p: Academy = arguments(body).ok_or(BAD)?;
            return finish_academy_account(
                tx,
                installation,
                &p.p_creation_id,
                p.p_user_id.as_deref(),
                &p.p_decision,
            )
            .await;
        }
        "/rest/v1/rpc/academy_reject_invitation_delivery" => {
            let p: Reject = arguments(body).ok_or(BAD)?;
            return academy_reject_invitation_delivery(tx, installation, &p.p_creation_id)
                .await
                .map(Value::Bool);
        }
        "/rest/v1/rpc/claim_company_participant_invitation" => {
            let p: Claim = arguments(body).ok_or(BAD)?;
            return claim_company_participant_invitation(tx, installation, &p.p_request_id).await;
        }
        "/rest/v1/rpc/finish_company_participant_invitation" => {
            let p: Finish = arguments(body).ok_or(BAD)?;
            finish_company_participant_invitation(tx, installation, &p.p_request_id, p.p_success)
                .await?;
        }
        "/rest/v1/rpc/reserve_academy_company_invitation" => {
            let p: Reserve = arguments(body).ok_or(BAD)?;
            return reserve_academy_company_invitation(
                tx,
                installation,
                &p.p_creator,
                &p.p_request_id,
                &p.p_email,
                &p.p_display_name,
                &p.p_course_id,
            )
            .await;
        }
        _ => return Err(DENIED),
    }
    Ok(Value::Null)
}
