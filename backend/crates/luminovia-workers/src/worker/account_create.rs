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
    let Some((operation, args)) = reservation(input) else {
        return (400, json!({"error":"invalid_request"}));
    };
    let (Some(email), Some(password)) = (args["p_email"].as_str(), input["password"].as_str())
    else {
        return (400, json!({"error":"invalid_request"}));
    };
    let result = match store.rpc(token, operation, &args).await {
        Ok(value) => value,
        Err(403) => return (403, json!({"error":"permission_required"})),
        Err(409) => return (409, json!({"error":"invalid_request"})),
        Err(400 | 422) => return (400, json!({"error":"invalid_request"})),
        Err(429) => return (429, json!({"error":"creation_rate_limited"})),
        Err(_) => return (503, json!({"error":"creation_unavailable"})),
    };
    let (creation_id, replay) = match creation_receipt(&result) {
        Ok(ready) => ready,
        Err((409, body)) => {
            if body["status"] == "failed"
                && let Some(creation_id) = body["creation_id"].as_str()
                && let Some(orphan_id) = auth.reserved_user(creation_id, email).await
                && !remove_with_retry(auth, &orphan_id, creation_id).await
            {
                return (503, json!({"error":"creation_unavailable"}));
            }
            return (409, body);
        }
        Err(response) => return response,
    };
    // A replay never repeats the Auth POST. Resume only a provable
    // match with the opaque server-issued reservation and verified email.
    let created_id = if replay {
        let Some(id) = auth.reserved_user(creation_id, email).await else {
            return (
                409,
                json!({"status":"in_progress","creation_id":creation_id}),
            );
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
                if let Err(err) = store.record_mail(creation_id, sent).await {
                    eprintln!("failed to record account creation mail status: {err}");
                }
                return (
                    201,
                    json!({"status":"created","user_id":user_id,"creation_id":creation_id,"access_email":if sent{"requested"}else{"failed"}}),
                );
            }
            Err(400 | 403) if !replay => {}
            _ => return (503, json!({"error":"creation_unavailable"})),
        }
    }
    // A definite failure transition commits the reservation to `failed`. Only
    // then may this request delete the UUID returned by its own Auth create.
    // On a later retry with the same idempotency key, any matching orphan is
    // removed via `reserved_user` before returning 409.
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
    if let Some(user_id) = created_id.as_deref().filter(|id| super::uuid(id))
        && !remove_with_retry(auth, user_id, creation_id).await
    {
        return (503, json!({"error":"creation_unavailable"}));
    }
    (502, json!({"error":"creation_failed"}))
}

async fn remove_with_retry(auth: &InviteAuth, user_id: &str, creation_id: &str) -> bool {
    const BACKOFF_MS: [u64; 2] = [150, 400];
    if auth.remove(user_id).await.is_ok() {
        return true;
    }
    for delay_ms in BACKOFF_MS {
        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
        if auth.remove(user_id).await.is_ok() {
            return true;
        }
    }
    eprintln!("account creation auth cleanup pending: creation_id={creation_id} user_id={user_id}");
    false
}

// The identity projection is local. Never serialize the password into the
// metadata envelope, user-scoped reservation, durable receipt or diagnostic.
fn reservation(input: &Value) -> Option<(&'static str, Value)> {
    if !super::academy_invite::valid_password(&input["password"]) {
        return None;
    }
    let metadata: serde_json::Map<String, Value> = input
        .as_object()?
        .iter()
        .filter(|(key, _)| key.as_str() != "password")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let envelope = Value::Object(serde_json::Map::from_iter([(
        "input".to_owned(),
        Value::Object(metadata),
    )]));
    let projected =
        luminovia_db::invoice_repository::identity_worker::account_creation_input_value(envelope);
    let account = projected.get("creation")?;
    let mut args = json!({
        "p_email":account["email"].as_str()?,
        "p_display_name":account["display_name"].as_str()?,
        "p_request_id":account["idempotency_key"].as_str()?
    });
    let operation = if let Some(company) = projected["participantCompany"].as_str() {
        args["p_organisation_id"] = json!(company);
        args["p_class_id"] = projected["class_id"].clone();
        "reserve_participant_account_creation"
    } else {
        args["p_role"] = account["role"].clone();
        args["p_organisation_id"] = account["organisation_id"].clone();
        "reserve_account_creation"
    };
    Some((operation, args))
}

// The creation coordinator returns only these four states. Project the
// public receipt explicitly, including on an idempotent retry.
fn creation_receipt(result: &Value) -> Result<(&str, bool), (u16, Value)> {
    let invalid = || (503, json!({"error":"service_unavailable"}));
    let id = result["creation_id"]
        .as_str()
        .filter(|id| super::uuid(id))
        .ok_or_else(invalid)?;
    match result["status"].as_str() {
        Some("reserved") => Ok((id, false)),
        Some("in_progress") => Ok((id, true)),
        Some("created") => {
            let user = result["user_id"]
                .as_str()
                .filter(|id| super::uuid(id))
                .ok_or_else(invalid)?;
            Err((
                200,
                json!({"status":"created","creation_id":id,"user_id":user}),
            ))
        }
        Some("failed") => Err((
            409,
            json!({"status":"failed","creation_id":id,"user_id":null}),
        )),
        _ => Err(invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str = "a1111111-1111-4111-8111-111111111111";
    const ORG: &str = "b2222222-2222-4222-8222-222222222222";
    const CLASS: &str = "c3333333-3333-4333-8333-333333333333";
    fn request(role: &str) -> Value {
        json!({"role":role,"display_name":" Alex ","email":"ALEX@example.org","password":"Fixture-123!","idempotency_key":KEY})
    }
    #[test]
    fn only_auth_gets_the_password_and_roles_cannot_be_substituted() {
        for role in [
            "admin",
            "management",
            "lecturer",
            "senior_lecturer",
            "participant",
            "guest",
            "client",
        ] {
            let mut input = request(role);
            if role == "client" {
                input["organisation_id"] = json!(ORG);
            }
            let (operation, args) = reservation(&input).unwrap();
            assert_eq!(operation, "reserve_account_creation");
            assert_eq!(
                args,
                json!({"p_email":"alex@example.org","p_display_name":"Alex","p_request_id":KEY,"p_role":role,"p_organisation_id":input["organisation_id"]})
            );
        }
        assert!(reservation(&request("client")).is_none());
        assert!(reservation(&request("owner")).is_none());
        for (key, value) in [
            ("password", "weak"),
            ("organisation_id", ORG),
            ("class_id", CLASS),
            ("override", "admin"),
        ] {
            let mut input = request("lecturer");
            input[key] = json!(value);
            assert!(reservation(&input).is_none());
        }
    }
    #[test]
    fn class_creation_requires_company_and_cannot_override_the_participant_role() {
        let mut input = request("participant");
        input["class_id"] = json!(CLASS);
        assert!(reservation(&input).is_none());
        input["organisation_id"] = json!(ORG);
        let (operation, args) = reservation(&input).unwrap();
        assert_eq!(operation, "reserve_participant_account_creation");
        assert_eq!(
            args,
            json!({"p_organisation_id":ORG,"p_class_id":CLASS,"p_request_id":KEY,"p_email":"alex@example.org","p_display_name":"Alex"})
        );
    }
    #[test]
    fn replay_never_authorizes_a_second_auth_creation_or_leaks_private_metadata() {
        let mut result =
            json!({"status":"reserved","creation_id":KEY,"email":"private@example.org"});
        assert_eq!(creation_receipt(&result), Ok((KEY, false)));
        result["status"] = json!("in_progress");
        assert_eq!(creation_receipt(&result), Ok((KEY, true)));
        result["status"] = json!("created");
        assert_eq!(creation_receipt(&result).unwrap_err().0, 503);
        result["user_id"] = json!(ORG);
        assert_eq!(
            creation_receipt(&result),
            Err((
                200,
                json!({"status":"created","creation_id":KEY,"user_id":ORG})
            ))
        );
        result["status"] = json!("unknown");
        assert_eq!(creation_receipt(&result).unwrap_err().0, 503);
    }
}
