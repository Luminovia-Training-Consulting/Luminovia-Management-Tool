//! Direct account creation with caller-scoped reservation and Auth
//! compensation guarded by an explicit reservation failure transition.
use super::{invite_auth::InviteAuth, invite_store::InviteStore};
use serde_json::{Value, json};

pub(super) async fn handle(
    store: &InviteStore,
    auth: &InviteAuth,
    token: &str,
    input: &Value,
) -> (u16, Value) {
    if !input.is_object() || !super::academy_invite::valid_password(&input["password"]) {
        return (400, json!({"error":"invalid_request"}));
    }
    let password = input["password"].as_str().unwrap_or_default();
    let metadata = Value::Object(
        input
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| k.as_str() != "password")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    );
    let envelope = json!({"input":metadata});
    let Ok(payload) = serde_json::to_vec(&envelope) else {
        return (400, json!({"error":"invalid_request"}));
    };
    let projected =
        luminovia_backend::invoice_repository::identity_worker::account_creation_input(&payload);
    if projected.is_null() {
        return (400, json!({"error":"invalid_request"}));
    }
    let (Some(creation), Some(participant_company), Some(class_id)) = (
        projected.get("creation").and_then(Value::as_object),
        projected.get("participantCompany"),
        projected.get("class_id"),
    ) else {
        return (503, json!({"error":"creation_unavailable"}));
    };
    let Some(email) = creation.get("email").and_then(Value::as_str) else {
        return (503, json!({"error":"creation_unavailable"}));
    };
    let Some(display_name) = creation.get("display_name").and_then(Value::as_str) else {
        return (503, json!({"error":"creation_unavailable"}));
    };
    let Some(role) = creation.get("role").and_then(Value::as_str) else {
        return (503, json!({"error":"creation_unavailable"}));
    };
    let Some(request_id) = creation.get("idempotency_key").and_then(Value::as_str) else {
        return (503, json!({"error":"creation_unavailable"}));
    };
    let organisation = creation.get("organisation_id").unwrap_or(&Value::Null);
    let input_role = input.get("role").and_then(Value::as_str);
    let participant_company = participant_company.as_str();
    let class_id = class_id.as_str();
    if !matches!(
        role,
        "admin"
            | "management"
            | "senior_lecturer"
            | "lecturer"
            | "client"
            | "participant"
            | "guest"
    ) || input_role != Some(role)
        || email.is_empty()
        || display_name.is_empty()
        || !super::invite_auth::uuid(request_id)
        || if role == "client" {
            !organisation.as_str().is_some_and(super::invite_auth::uuid)
        } else {
            !organisation.is_null()
        }
        || participant_company
            .is_some_and(|id| role != "participant" || !super::invite_auth::uuid(id))
        || class_id.is_some_and(|id| !super::invite_auth::uuid(id) || participant_company.is_none())
    {
        return (503, json!({"error":"creation_unavailable"}));
    }
    let common = json!({
        "p_email":email,
        "p_display_name":display_name,
        "p_request_id":request_id
    });
    let reservation = if let Some(company) = participant_company {
        let mut args = common;
        args["p_organisation_id"] = json!(company);
        args["p_class_id"] = class_id.map_or(Value::Null, |id| json!(id));
        store
            .rpc(token, "reserve_participant_account_creation", &args)
            .await
    } else {
        let mut args = common;
        args["p_role"] = json!(role);
        args["p_organisation_id"] = organisation.clone();
        store.rpc(token, "reserve_account_creation", &args).await
    };
    let result = match reservation {
        Ok(value) => value,
        Err(403) => return (403, json!({"error":"permission_required"})),
        Err(409) => return (409, json!({"error":"invalid_request"})),
        Err(_) => return (400, json!({"error":"invalid_request"})),
    };
    let Some(status) = result.get("status").and_then(Value::as_str) else {
        return (503, json!({"error":"service_unavailable"}));
    };
    if !matches!(status, "reserved" | "in_progress") {
        return (if status == "created" { 200 } else { 409 }, result);
    }
    let Some(creation_id) = result
        .get("creation_id")
        .and_then(Value::as_str)
        .filter(|id| super::invite_auth::uuid(id))
    else {
        return (503, json!({"error":"service_unavailable"}));
    };
    // A replay never repeats the Auth POST. Resume only a provable
    // match with the opaque server-issued reservation and verified email.
    let created_id = if status == "in_progress" {
        let Some(id) = auth.reserved_user(creation_id, email).await else {
            return (409, result);
        };
        Some(id)
    } else {
        match auth.provision(email, password, Some(creation_id)).await {
            Ok(id) => Some(id),
            Err(super::invite_auth::InviteError::Rejected) => None,
            Err(super::invite_auth::InviteError::Uncertain) => {
                return (503, json!({"error":"creation_unavailable"}));
            }
        }
    };
    if let Some(user_id) = created_id.as_deref() {
        match store
            .identity(
                "complete_account_creation",
                &json!({
                    "p_creation_id":creation_id,"p_user_id":user_id,"p_success":true
                }),
            )
            .await
        {
            Ok(Value::Null) => {
                let sent = auth.access_mail(email).await;
                let _ = store.record_mail(creation_id, sent).await;
                return (
                    201,
                    json!({"status":"created","user_id":user_id,"creation_id":creation_id,"access_email":if sent{"requested"}else{"failed"}}),
                );
            }
            Err(400 | 403) if status == "reserved" => {}
            _ => return (503, json!({"error":"creation_unavailable"})),
        }
    }
    // A definite failure transition commits the reservation to `failed`. Only
    // then may this request delete the UUID returned by its own Auth create.
    let failed = store
        .identity(
            "complete_account_creation",
            &json!({
                "p_creation_id":creation_id,
                "p_user_id":Value::Null,
                "p_success":false
            }),
        )
        .await
        .is_ok_and(|value| value.is_null());
    if !failed {
        return (503, json!({"error":"service_unavailable"}));
    }
    if let Some(user_id) = created_id
        .as_deref()
        .filter(|id| super::invite_auth::uuid(id))
    {
        if auth.remove(user_id).await.is_err() {
            return (503, json!({"error":"creation_unavailable"}));
        }
    }
    (502, json!({"error":"creation_failed"}))
}
