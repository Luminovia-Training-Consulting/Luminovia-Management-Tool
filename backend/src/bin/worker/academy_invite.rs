//! Academy account invitation and company-scoped participant delivery.
use super::{
    invite_auth::{InviteAuth, InviteError},
    invite_store::InviteStore,
    uuid,
};
use serde_json::{Value, json};

pub(super) async fn handle(
    store: &InviteStore,
    auth: &InviteAuth,
    token: &str,
    input: &Value,
    company: bool,
    retry: Option<&str>,
    enabled: bool,
) -> (u16, Value) {
    if !company && !auth.verify(token).await {
        return reply(401, "authentication_required");
    }
    let Some(obj) = input.as_object() else {
        return reply(400, "invalid_request");
    };
    if company && retry.is_some() {
        return reply(400, "invalid_request");
    }
    if (company || retry.is_some()) && obj.contains_key("password") {
        return reply(400, "invalid_request");
    }
    if let Some(id) = retry {
        if !uuid(id) {
            return reply(400, "invalid_request");
        }
    }

    let kind = if company {
        "academy_company"
    } else if retry.is_some() {
        "academy_retry"
    } else {
        "academy"
    };
    let metadata = Value::Object(
        obj.iter()
            .filter(|(k, _)| k.as_str() != "password")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    );
    let Some(normalized) = super::account_invite::normalized(kind, &metadata) else {
        return reply(400, "invalid_request");
    };
    let (mode, mut invitation, course) = {
        let Some(mode) = normalized["mode"].as_str() else {
            return reply(400, "invalid_request");
        };
        let invitation = match from_value(&normalized["invitation"]) {
            Some(v) => v,
            None => return reply(400, "invalid_request"),
        };
        let course = normalized["course"].as_str().map(str::to_owned);
        (mode, invitation, course)
    };
    let password = obj.get("password");
    if (mode == "password" && !password.is_some_and(valid_password))
        || (mode == "invite" && password.is_some())
    {
        return reply(400, "invalid_request");
    }

    if (company || retry.is_some()) && mode != "invite" {
        return reply(503, "creation_unavailable");
    }
    if mode == "invite" && !enabled {
        return reply(503, "invitations_disabled");
    }

    let reserved = if let Some(source) = retry {
        store.rpc(token, "academy_reserve_invitation_delivery_retry", &json!({
            "p_invitation_id":source,"p_email":invitation.email,"p_request_id":invitation.idempotency_key,
        })).await
    } else if company {
        let actor = match store
            .rpc(token, "portal_access", &json!({"p_include_actor":true}))
            .await
        {
            Ok(Value::String(actor)) if uuid(&actor) => actor,
            _ => return reply(401, "authentication_required"),
        };
        store
            .identity(
                "reserve_academy_company_invitation",
                &json!({
                    "p_request_id":invitation.idempotency_key,"p_email":invitation.email,
                    "p_display_name":invitation.display_name,"p_creator":actor,"p_course_id":course,
                }),
            )
            .await
    } else {
        store
            .rpc(
                token,
                "reserve_academy_account",
                &json!({
                    "p_request_id":invitation.idempotency_key,"p_email":invitation.email,
                    "p_display_name":invitation.display_name,"p_role":invitation.role,
                    "p_organisation_id":invitation.organisation_id,"p_mode":mode,
                }),
            )
            .await
    };
    let record = match reserved {
        Ok(record) => record,
        Err(403) => return reply(403, "permission_required"),
        Err(460) => return reply(409, "academy_seat_limit"),
        Err(409) => return reply(409, "creation_conflict"),
        Err(429) => {
            return if company {
                requested()
            } else {
                reply(429, "creation_rate_limited")
            };
        }
        Err(400 | 422) => return reply(400, "invalid_request"),
        Err(_) => return reply(503, "creation_unavailable"),
    };
    if company && record["status"] == "requested" {
        return requested();
    }
    let Some(creation) = record["creation_id"].as_str().filter(|s| uuid(s)) else {
        return reply(503, "creation_unavailable");
    };
    if retry.is_some() {
        let Some(recovered) = retry_target(&record, &invitation) else {
            return reply(503, "creation_unavailable");
        };
        invitation = recovered;
    }
    let receipt = |status: u16, user: &str| {
        if company {
            requested()
        } else {
            (status, json!({"status":"created","user_id":user}))
        }
    };
    if record["status"] == "created" {
        if let Some(user) = record["user_id"].as_str().filter(|s| uuid(s)) {
            return receipt(200, user);
        }
    }
    if record["status"] == "in_progress" {
        return if company {
            requested()
        } else {
            (202, json!({"status":"in_progress"}))
        };
    }
    if !matches!(record["status"].as_str(), Some("reserved" | "cleanup")) {
        return if company {
            requested()
        } else {
            reply(409, "creation_conflict")
        };
    }

    let password = password.and_then(Value::as_str);
    let mut created: Option<String> = None;
    let mut denied = false;
    if record["status"] == "reserved" {
        let delivered = if mode == "invite" {
            auth.invite(&invitation.email).await
        } else if let Some(password) = password {
            auth.create(&invitation.email, password)
                .await
                .map_err(|_| InviteError::Uncertain)
        } else {
            Err(InviteError::Uncertain)
        };
        match delivered {
            Ok(user) if uuid(&user) => {
                created = Some(user.clone());
                let completion = store
                    .identity(
                        "finish_academy_account",
                        &json!({
                            "p_creation_id":creation,"p_user_id":user,"p_decision":"complete",
                        }),
                    )
                    .await;
                denied = matches!(completion, Err(403));
                if let Ok(done) = completion {
                    if done["status"] == "created" && done["user_id"] == user {
                        if mode == "password" {
                            let mail = auth.access_mail(&invitation.email).await;
                            return (
                                201,
                                json!({"status":"created","user_id":user,
                                "access_email":if mail {"requested"} else {"failed"}}),
                            );
                        }
                        return receipt(201, &user);
                    }
                }
            }
            Err(InviteError::Rejected) if mode == "invite" => {
                if store
                    .identity(
                        "academy_reject_invitation_delivery",
                        &json!({"p_creation_id":creation}),
                    )
                    .await
                    == Ok(Value::Bool(true))
                {
                    return if company {
                        requested()
                    } else {
                        reply(502, "creation_failed")
                    };
                }
            }
            _ => {}
        }
    }
    let cleanup = match store
        .identity(
            "finish_academy_account",
            &json!({
                "p_creation_id":creation,"p_user_id":created,"p_decision":"cleanup",
            }),
        )
        .await
    {
        Ok(value) => value,
        Err(_) => {
            return if company {
                requested()
            } else {
                reply(502, "creation_failed")
            };
        }
    };
    if cleanup["status"] == "created" {
        if let Some(user) = cleanup["user_id"].as_str().filter(|s| uuid(s)) {
            return receipt(200, user);
        }
    }
    if cleanup["status"] == "cleanup" {
        if let Some(user) = cleanup["user_id"].as_str().filter(|s| uuid(s)) {
            if auth.remove(user).await.is_ok() {
                let discarded = store
                    .identity(
                        "finish_academy_account",
                        &json!({
                            "p_creation_id":creation,"p_user_id":user,"p_decision":"discard",
                        }),
                    )
                    .await;
                if !discarded.is_ok_and(|v| v["status"] == "failed") {
                    return if company {
                        requested()
                    } else {
                        reply(502, "creation_failed")
                    };
                }
            } else {
                return if company {
                    requested()
                } else {
                    reply(502, "creation_failed")
                };
            }
        }
    }
    if company {
        requested()
    } else if denied {
        reply(403, "permission_required")
    } else {
        reply(502, "creation_failed")
    }
}

struct Invitation {
    email: String,
    display_name: String,
    idempotency_key: String,
    role: String,
    organisation_id: Option<String>,
}
// A corrected address is the only mutable field. Tenant, role and display
// name are recovered from the protected reservation and validated together.
fn retry_target(record: &Value, request: &Invitation) -> Option<Invitation> {
    let stored = json!({"email":record["email"],"display_name":record["display_name"],
            "idempotency_key":request.idempotency_key,"mode":"invite",
            "role":record["role"],"organisation_id":record["organisation_id"]});
    let projected = super::account_invite::normalized("academy", &stored)?;
    let target = from_value(&projected["invitation"])?;
    (target.email == request.email).then_some(target)
}

fn from_value(value: &Value) -> Option<Invitation> {
    Some(Invitation {
        email: value["email"].as_str()?.to_owned(),
        display_name: value["display_name"].as_str()?.to_owned(),
        idempotency_key: value["idempotency_key"].as_str()?.to_owned(),
        role: value["role"].as_str()?.to_owned(),
        organisation_id: value["organisation_id"].as_str().map(str::to_owned),
    })
}
pub(super) fn valid_password(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        (8..=128).contains(&s.encode_utf16().count())
            && s.chars().any(|c| c.is_ascii_uppercase())
            && s.chars().any(|c| c.is_ascii_lowercase())
            && s.chars().any(|c| c.is_ascii_digit())
            && s.chars().any(|c| "!@#$%^&*()_+-=[]{}|;:,.<>?/".contains(c))
            && !s.bytes().any(|b| b < 0x20 || b == 0x7f)
    })
}
fn reply(status: u16, error: &str) -> (u16, Value) {
    (status, json!({"error":error}))
}
fn requested() -> (u16, Value) {
    (202, json!({"status":"requested"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_policy_checks_length_character_classes_and_controls() {
        assert!(valid_password(&json!("Abcdefg1!")));
        assert!(!valid_password(&json!("Abcde1!")));
        assert!(!valid_password(&json!("abcdefgh1!")));
        assert!(!valid_password(&json!("ABCDEFGH1!")));
        assert!(!valid_password(&json!("Abcdefghi!")));
        assert!(!valid_password(&json!("Abcdefg1!\n")));
        assert!(!valid_password(&json!(42)));
    }

    #[test]
    fn corrected_invitation_binds_recipient_and_restores_approved_company() {
        let key = "a1111111-1111-4111-8111-111111111111";
        let org = "b2222222-2222-4222-8222-222222222222";
        let request=from_value(&json!({"email":"new@example.org","display_name":"","role":"lecturer","idempotency_key":key})).unwrap();
        let mut record = json!({"email":"NEW@example.org","display_name":"Alex","role":"participant","organisation_id":org});
        let target = retry_target(&record, &request).unwrap();
        assert_eq!(target.organisation_id.as_deref(), Some(org));
        assert_eq!(target.role, "participant");
        assert_eq!(target.display_name, "Alex");
        assert_eq!(target.idempotency_key, key);
        record["email"] = json!("unrelated@example.org");
        assert!(retry_target(&record, &request).is_none());
        record["email"] = json!("new@example.org");
        record["organisation_id"] = Value::Null;
        assert!(retry_target(&record, &request).is_none());
    }

    #[test]
    fn invitation_projection_requires_core_fields() {
        assert!(from_value(&json!({"email":"a@b.test","display_name":"A","idempotency_key":"k","role":"lecturer"})).is_some());
        assert!(
            from_value(&json!({"email":"a@b.test","display_name":"A","role":"lecturer"})).is_none()
        );
        // The normalizer may omit an organisation for individual invitations,
        // but a present value must retain its string value in the projection.
        let individual = from_value(&json!({"email":"a@b.test","display_name":"A","idempotency_key":"k","role":"lecturer","organisation_id":null})).unwrap();
        assert_eq!(individual.organisation_id, None);
        let company = from_value(&json!({"email":"a@b.test","display_name":"A","idempotency_key":"k","role":"participant","organisation_id":"org-1"})).unwrap();
        assert_eq!(company.organisation_id.as_deref(), Some("org-1"));
        for malformed in [
            json!({"email":1,"display_name":"A","idempotency_key":"k","role":"lecturer"}),
            json!({"email":"a@b.test","display_name":"A","idempotency_key":"k","role":null}),
        ] {
            assert!(from_value(&malformed).is_none());
        }
    }
}
