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
    if retry.is_some_and(|id| !super::uuid(id)) {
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
        Err(400) => return (400, json!({"error":"invalid_request"})),
        Err(409) => return (409, json!({"status":"idempotency_conflict"})),
        Err(429) => return (429, json!({"status":"throttled"})),
        Err(_) => return unavailable(),
    };
    let invitation_id = match reservation_id(&reserved) {
        Ok(id) => id,
        Err(response) => return response,
    };
    if retry.is_some() {
        let Some(recovered) = retry_target(&reserved, &invitation) else {
            return unavailable();
        };
        invitation = recovered;
        if let Some(dispatch) = reserved.get("dispatch_id") {
            let Some(dispatch_id) = dispatch.as_str().filter(|id| super::uuid(id)) else {
                return unavailable();
            };
            let outcome =
                deliver_company(store, auth, dispatch_id, &invitation, Some(invitation_id)).await;
            return (
                if outcome == "failed" { 502 } else { 200 },
                json!({"status":outcome,"invitation_id":invitation_id}),
            );
        }
    }
    match send(store, auth, invitation_id, &invitation).await {
        Some(true) => (200, json!({"status":"sent","invitation_id":invitation_id})),
        Some(false) => (
            502,
            json!({"status":"failed","invitation_id":invitation_id}),
        ),
        None => unavailable(),
    }
}

// Only a new, identified reservation authorizes a send. Never forward
// arbitrary provider fields or accept an unknown state as success.
fn reservation_id(receipt: &Value) -> Result<&str, (u16, Value)> {
    let id = match receipt.get("invitation_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if super::uuid(s) => Some(s.as_str()),
        _ => return Err(unavailable()),
    };
    let status = receipt["status"].as_str().ok_or_else(unavailable)?;
    let http = match status {
        "reserved" => return id.ok_or_else(unavailable),
        "throttled" => 429,
        "idempotency_conflict" => 409,
        "already_sent" | "failed" if id.is_some() => 200,
        "in_progress" => 200,
        _ => return Err(unavailable()),
    };
    let mut body = json!({"status":status});
    if let Some(id) = id {
        body["invitation_id"] = json!(id);
    }
    Err((http, body))
}

fn unavailable() -> (u16, Value) {
    (503, json!({"error":"service_unavailable"}))
}

// A correction changes only the address. The original authority supplies
// the frozen role, organisation and display name for the replacement.
fn retry_target(reserved: &Value, request: &Value) -> Option<Value> {
    let mut fields = json!({
        "email":reserved["email"], "display_name":reserved["display_name"],
        "organisation_id":reserved["organisation_id"],"idempotency_key":request["idempotency_key"]
    });
    let kind = if reserved.get("dispatch_id").is_some() {
        if reserved["role"] != "participant" {
            return None;
        }
        "participant"
    } else {
        fields["role"] = reserved["role"].clone();
        "account"
    };
    let target = normalized(kind, &fields)?;
    (target["email"] == request["email"]).then_some(target)
}

// An uncertain completion is never reported as a successful delivery.
async fn send(store: &InviteStore, auth: &InviteAuth, id: &str, target: &Value) -> Option<bool> {
    let email = target["email"].as_str()?;
    let display = target["display_name"].as_str()?;
    let (success, operation, args) = match auth.invite(email).await {
        Ok(user) => (
            true,
            "complete_account_invitation",
            json!({
                "p_invitation_id":id,"p_user_id":user,"p_display_name":display,"p_success":true
            }),
        ),
        Err(error) => (
            false,
            "complete_invitation_delivery_failure",
            json!({
                "p_invitation_id":id,"p_definite_rejection":matches!(error,InviteError::Rejected)
            }),
        ),
    };
    store.identity(operation, &args).await.ok()?;
    Some(success)
}

fn claimed_id<'a>(
    claim: &'a Value,
    dispatch: &str,
    target: &Value,
    expected: Option<&str>,
) -> Option<&'a str> {
    let id = claim["invitation_id"]
        .as_str()
        .filter(|id| super::uuid(id))?;
    if claim["deliver"] != true
        || claim["role"] != "participant"
        || !claim["request_id"].as_str()?.eq_ignore_ascii_case(dispatch)
        || expected.is_some_and(|v| !v.eq_ignore_ascii_case(id))
        || claim["email"].as_str()? != target["email"].as_str()?
        || claim["display_name"].as_str()? != target["display_name"].as_str()?
    {
        return None;
    }
    for field in ["organisation_id", "idempotency_key"] {
        let value = claim[field].as_str()?;
        if !super::uuid(value) || !value.eq_ignore_ascii_case(target[field].as_str()?) {
            return None;
        }
    }
    Some(id)
}

pub(super) async fn deliver_company(
    store: &InviteStore,
    auth: &InviteAuth,
    request_id: &str,
    target: &Value,
    expected: Option<&str>,
) -> &'static str {
    let Ok(claim) = store
        .identity(
            "claim_company_participant_invitation",
            &json!({"p_request_id":request_id}),
        )
        .await
    else {
        return "in_progress";
    };
    let Some(id) = claimed_id(&claim, request_id, target, expected) else {
        return "in_progress";
    };
    let Some(success) = send(store, auth, id, target).await else {
        return "in_progress";
    };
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
    let value = luminovia_backend::invoice_repository::identity_worker::normalize_invitation_value(
        &json!({"kind":kind,"input":input}),
    );
    (!value.is_null()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str = "a1111111-1111-4111-8111-111111111111";
    const ORG: &str = "b2222222-2222-4222-8222-222222222222";
    const DISPATCH: &str = "c3333333-3333-4333-8333-333333333333";
    const ID: &str = "d4444444-4444-4444-8444-444444444444";
    fn request() -> Value {
        json!({"email":"new@example.org","idempotency_key":KEY})
    }
    #[test]
    fn only_a_fresh_reservation_can_send_and_existing_states_are_redacted() {
        for (status, http) in [
            ("already_sent", 200),
            ("in_progress", 200),
            ("failed", 200),
            ("idempotency_conflict", 409),
            ("throttled", 429),
        ] {
            let receipt = json!({"status":status,"invitation_id":ID,"email":"private@example.org","dispatch_id":DISPATCH});
            assert_eq!(
                reservation_id(&receipt),
                Err((http, json!({"status":status,"invitation_id":ID})))
            );
        }
        for receipt in [
            json!({"status":"reserved"}),
            json!({"status":"unknown"}),
            json!({"status":"already_sent","invitation_id":{"email":"private@example.org"}}),
        ] {
            assert_eq!(reservation_id(&receipt), Err(unavailable()));
        }
        assert_eq!(
            reservation_id(&json!({"status":"reserved","invitation_id":ID})),
            Ok(ID)
        );
        assert_eq!(
            reservation_id(&json!({"status":"in_progress"})),
            Err((200, json!({"status":"in_progress"})))
        );
    }
    #[test]
    fn correction_preserves_original_role_and_rejects_recipient_changes() {
        let mut receipt = json!({"email":"NEW@example.org","display_name":"Alex","role":"client","organisation_id":ORG});
        let target = retry_target(&receipt, &request()).unwrap();
        assert_eq!(
            target,
            json!({"email":"new@example.org","display_name":"Alex","role":"client","organisation_id":ORG,"idempotency_key":KEY})
        );
        for (field, value) in [
            ("email", "other@example.org"),
            ("role", "owner"),
            ("dispatch_id", DISPATCH),
        ] {
            let mut bad = receipt.clone();
            bad[field] = json!(value);
            assert!(retry_target(&bad, &request()).is_none());
        }
        receipt["role"] = json!("participant");
        assert!(retry_target(&receipt, &request()).is_none());
    }
    #[test]
    fn company_invitation_requires_matching_dispatch_and_authorized_identity() {
        let receipt = json!({"email":"new@example.org","display_name":"Alex","role":"participant","organisation_id":ORG,"dispatch_id":DISPATCH});
        let target = retry_target(&receipt, &request()).unwrap();
        let mut claim = target.clone();
        claim["request_id"] = json!(DISPATCH);
        claim["invitation_id"] = json!(ID);
        claim["deliver"] = json!(true);
        claim["organisation_id"] = json!(ORG.to_ascii_uppercase());
        for expected in [None, Some(ID)] {
            assert_eq!(claimed_id(&claim, DISPATCH, &target, expected), Some(ID));
            for field in [
                "deliver",
                "request_id",
                "email",
                "display_name",
                "role",
                "organisation_id",
                "idempotency_key",
            ] {
                let mut bad = claim.clone();
                bad[field] = json!(ID);
                assert_eq!(
                    claimed_id(&bad, DISPATCH, &target, expected),
                    None,
                    "{field}"
                );
                bad.as_object_mut().unwrap().remove(field);
                assert_eq!(
                    claimed_id(&bad, DISPATCH, &target, expected),
                    None,
                    "{field}"
                );
            }
        }
        assert_eq!(claimed_id(&claim, DISPATCH, &target, Some(KEY)), None);
    }
}
