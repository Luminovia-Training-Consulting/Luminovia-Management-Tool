//! Storage-only account invitation and retry flow. Reservations remain
//! caller-scoped; only the Auth send and durable receipts use identity IPC.
use super::{
    invite_auth::{InviteAuth, InviteError},
    invite_store::InviteStore,
};
use serde_json::{Value, json};

pub(super) async fn handle(
    store: &InviteStore,
    auth: &InviteAuth,
    token: &str,
    input: &Value,
    retry: Option<&str>,
) -> (u16, Value) {
    if retry.is_some_and(|id| !super::invite_auth::uuid(id)) {
        return (400, json!({"error":"invalid_request"}));
    }
    let Some(mut invitation) = normalized("account", input) else {
        return (400, json!({"error":"invalid_request"}));
    };
    if retry.is_some()
        && !input.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|key| matches!(key.as_str(), "email" | "idempotency_key"))
        })
    {
        return (400, json!({"error":"invalid_request"}));
    }

    let reservation = if let Some(id) = retry {
        store
            .rpc(
                token,
                "reserve_invitation_delivery_retry",
                &json!({
                    "p_invitation_id":id,
                    "p_email":invitation["email"],
                    "p_request_id":invitation["idempotency_key"]
                }),
            )
            .await
    } else {
        store
            .rpc(
                token,
                "reserve_account_invitation",
                &json!({
                    "p_email":invitation["email"],
                    "p_display_name":invitation["display_name"],
                    "p_role":invitation["role"],
                    "p_organisation_id":invitation["organisation_id"],
                    "p_idempotency_key":invitation["idempotency_key"]
                }),
            )
            .await
    };
    let reserved = match reservation {
        Ok(value) => value,
        Err(403) => return (403, json!({"error":"permission_required"})),
        Err(_) => return (400, json!({"error":"invalid_request"})),
    };
    let Some(status) = reserved.get("status").and_then(Value::as_str) else {
        return (503, json!({"error":"service_unavailable"}));
    };
    let invitation_id = reserved
        .get("invitation_id")
        .cloned()
        .unwrap_or(Value::Null);
    if status != "reserved" {
        let http = match status {
            "throttled" => 429,
            "idempotency_conflict" => 409,
            _ => 200,
        };
        let mut body = json!({"status":status});
        if let Some(value) = reserved.get("invitation_id") {
            body["invitation_id"] = value.clone();
        }
        return (http, body);
    }

    if retry.is_some() {
        if let (Some(invitation_id), Some(dispatch_id)) = (
            invitation_id
                .as_str()
                .filter(|id| super::invite_auth::uuid(id)),
            reserved
                .get("dispatch_id")
                .and_then(Value::as_str)
                .filter(|id| super::invite_auth::uuid(id)),
        ) {
            let outcome = deliver_company(store, auth, dispatch_id).await;
            return (
                if outcome == "failed" { 502 } else { 200 },
                json!({"status":outcome,"invitation_id":invitation_id}),
            );
        }
        let Some(recovered) = normalized(
            "account",
            &json!({
                "email":reserved["email"],
                "display_name":reserved["display_name"],
                "role":reserved["role"],
                "organisation_id":reserved["organisation_id"],
                "idempotency_key":invitation["idempotency_key"]
            }),
        ) else {
            return (503, json!({"error":"service_unavailable"}));
        };
        invitation = recovered;
    }
    let Some(invitation_id) = invitation_id
        .as_str()
        .filter(|id| super::invite_auth::uuid(id))
    else {
        return (503, json!({"error":"service_unavailable"}));
    };
    let email = match invitation["email"].as_str() {
        Some(value) => value,
        None => return (503, json!({"error":"service_unavailable"})),
    };
    let display_name = match invitation["display_name"].as_str() {
        Some(value) => value,
        None => return (503, json!({"error":"service_unavailable"})),
    };
    let user_id = match auth.invite(email).await {
        Ok(user) => user,
        Err(error) => {
            let complete = store
                .identity(
                    "complete_invitation_delivery_failure",
                    &json!({
                        "p_invitation_id":invitation_id,
                        "p_definite_rejection":matches!(error, InviteError::Rejected)
                    }),
                )
                .await;
            if complete.is_err() {
                return (503, json!({"error":"service_unavailable"}));
            }
            return (
                502,
                json!({"status":"failed","invitation_id":invitation_id}),
            );
        }
    };
    {
        let result = store
            .identity(
                "complete_account_invitation",
                &json!({
                    "p_invitation_id":invitation_id,
                    "p_user_id":user_id,
                    "p_display_name":display_name,
                    "p_success":true
                }),
            )
            .await;
        if result.is_err() {
            return (503, json!({"error":"service_unavailable"}));
        }
    }
    (200, json!({"status":"sent","invitation_id":invitation_id}))
}

pub(super) async fn deliver_company(
    store: &InviteStore,
    auth: &InviteAuth,
    request_id: &str,
) -> &'static str {
    let claimed = match store
        .identity(
            "claim_company_participant_invitation",
            &json!({"p_request_id":request_id}),
        )
        .await
    {
        Ok(value) => value,
        Err(_) => return "in_progress",
    };
    let Some(delivery) = claimed.as_object() else {
        return "in_progress";
    };
    let (
        Some(invitation_id),
        Some(organisation_id),
        Some(email),
        Some(display_name),
        Some(key),
        Some(role),
    ) = (
        delivery.get("invitation_id").and_then(Value::as_str),
        delivery.get("organisation_id").and_then(Value::as_str),
        delivery.get("email").and_then(Value::as_str),
        delivery.get("display_name").and_then(Value::as_str),
        delivery.get("idempotency_key").and_then(Value::as_str),
        delivery.get("role").and_then(Value::as_str),
    )
    else {
        return "in_progress";
    };
    if delivery.get("deliver") != Some(&Value::Bool(true))
        || !super::invite_auth::uuid(invitation_id)
        || !super::invite_auth::uuid(organisation_id)
        || !super::invite_auth::uuid(key)
        || role != "participant"
    {
        return "in_progress";
    }
    let (success, user_id, definite) = match auth.invite(email).await {
        Ok(user) => (true, Some(user), false),
        Err(error) => (false, None, matches!(error, InviteError::Rejected)),
    };
    if success {
        if store
            .identity(
                "complete_account_invitation",
                &json!({
                    "p_invitation_id":invitation_id,
                    "p_user_id":user_id,
                    "p_display_name":display_name,
                    "p_success":true
                }),
            )
            .await
            .is_err()
        {
            return "in_progress";
        }
    } else if store
        .identity(
            "complete_invitation_delivery_failure",
            &json!({
                "p_invitation_id":invitation_id,
                "p_definite_rejection":definite
            }),
        )
        .await
        .is_err()
    {
        return "in_progress";
    }
    match store
        .identity(
            "finish_company_participant_invitation",
            &json!({"p_request_id":request_id,"p_success":success}),
        )
        .await
    {
        Ok(_) if success => "sent",
        Ok(_) => "failed",
        Err(_) => "in_progress",
    }
}

pub(super) fn normalized(kind: &str, input: &Value) -> Option<Value> {
    let payload = serde_json::to_vec(&json!({"kind":kind,"input":input})).ok()?;
    let value =
        luminovia_backend::invoice_repository::identity_worker::normalize_invitation(&payload);
    (!value.is_null()).then_some(value)
}
