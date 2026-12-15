use super::{invite_auth::InviteAuth, invite_store::InviteStore};
use serde_json::{Value, json};

fn uuid(value: &Value) -> Option<&str> {
    value.as_str().filter(|v| super::invite_auth::uuid(v))
}

fn error(status: u16, code: &str) -> (u16, Value) {
    (status, json!({"error":code}))
}

fn requested() -> (u16, Value) {
    (202, json!({"status":"requested"}))
}

/// Create a company participant invitation while keeping delivery state private.
pub(super) async fn handle(
    store: &InviteStore,
    auth: &InviteAuth,
    token: &str,
    input: &Value,
) -> (u16, Value) {
    let Some(normalized) = super::account_invite::normalized("participant", input) else {
        return error(400, "invalid_request");
    };
    let Some(organisation) = uuid(&normalized["organisation_id"]) else {
        return error(400, "invalid_request");
    };
    let (name, mut args) = if let Some(class_id) = uuid(&normalized["class_id"]) {
        (
            "reserve_class_participant_invitation",
            json!({"p_organisation_id":organisation,"p_class_id":class_id}),
        )
    } else {
        (
            "reserve_company_participant_invitation",
            json!({"p_organisation_id":organisation}),
        )
    };
    args["p_email"] = normalized["email"].clone();
    args["p_display_name"] = normalized["display_name"].clone();
    args["p_request_id"] = normalized["idempotency_key"].clone();
    let reservation = match store.rpc(token, name, &args).await {
        Ok(value) => value,
        Err(403) => return error(403, "permission_required"),
        Err(409) => return error(409, "invalid_request"),
        Err(400) => return error(400, "invalid_request"),
        Err(_) => return error(503, "invitation_unavailable"),
    };
    let Some(request_id) = uuid(&reservation["request_id"]).map(str::to_owned) else {
        return requested();
    };

    super::account_invite::deliver_company(store, auth, &request_id).await;
    requested()
}
