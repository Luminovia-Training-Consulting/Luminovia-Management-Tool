use serde_json::{Map, Value, json};

pub(super) const ROLES: [&str; 7] = [
    "admin",
    "management",
    "senior_lecturer",
    "lecturer",
    "client",
    "participant",
    "guest",
];

fn allowed_keys(object: &Map<String, Value>, keys: &[&str]) -> bool {
    object.keys().all(|key| keys.contains(&key.as_str()))
}
fn valid_uuid(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|s| super::parse_uuid_bytes(s).is_ok())
}
fn roles(value: &Value, nonempty: bool) -> Option<&Vec<Value>> {
    let values = value.as_array()?;
    if (nonempty && values.is_empty())
        || values.len() > ROLES.len()
        || values
            .iter()
            .any(|v| !v.as_str().is_some_and(|s| ROLES.contains(&s)))
    {
        return None;
    }
    Some(values)
}
fn role_command_for(target: &str, input: &Value) -> Option<Value> {
    let user = target;
    if super::parse_uuid_bytes(user).is_err() {
        return None;
    }
    let payload = input.as_object()?;
    if !allowed_keys(
        payload,
        &[
            "roles",
            "expected_roles",
            "organisation_id",
            "participant_placement",
        ],
    ) {
        return None;
    }
    let assigned = roles(payload.get("roles")?, true)?;
    let organisation = payload.get("organisation_id");
    if organisation.is_some_and(|v| !valid_uuid(v)) {
        return None;
    }
    let placement = payload.get("participant_placement");
    let placement_values = if let Some(value) = placement {
        if !assigned.iter().any(|r| r.as_str() == Some("participant")) {
            return None;
        }
        let p = value.as_object()?;
        if !allowed_keys(p, &["organisation_id", "class_id"])
            || !valid_uuid(p.get("organisation_id")?)
        {
            return None;
        }
        let class = p.get("class_id");
        if class.is_some_and(|v| !v.is_null() && !valid_uuid(v)) {
            return None;
        }
        Some((p.get("organisation_id")?, class))
    } else {
        None
    };

    let expected = payload.get("expected_roles");
    let (name, args) = if let Some(expected) = expected {
        let expected = roles(expected, false)?;
        let mut args = json!({"p_user_id":user,"p_roles":assigned,"p_expected_roles":expected});
        if let Some(org) = organisation {
            args["p_organisation_id"] = org.clone();
        }
        if let Some((org, class)) = placement_values {
            args["p_participant_organisation_id"] = org.clone();
            args["p_participant_class_id"] = class.cloned().unwrap_or(Value::Null);
        }
        ("set_account_roles_checked", args)
    } else if let Some((org, class)) = placement_values {
        let class = class.cloned().unwrap_or(Value::Null);
        (
            "set_roles_with_participant_company",
            json!({"p_user_id":user,"p_roles":assigned,
            "p_organisation_id":org,"p_class_id":class,"p_client_organisation_id":organisation.cloned().unwrap_or(Value::Null)}),
        )
    } else {
        let mut args = json!({"p_user_id":user,"p_roles":assigned});
        if let Some(org) = organisation {
            args["p_organisation_id"] = org.clone();
        }
        (
            if organisation.is_some() {
                "set_account_roles_with_organisation"
            } else {
                "set_account_roles"
            },
            args,
        )
    };
    Some(json!({"name":name,"args":args}))
}

/// Project the account roles route into its validated RPC name and arguments.
pub fn role_command(body: &[u8]) -> Value {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Value::Null;
    };
    let Some(wrapper) = value.as_object() else {
        return Value::Null;
    };
    if wrapper.len() != 2 || !wrapper.contains_key("target") || !wrapper.contains_key("input") {
        return Value::Null;
    }
    let Some(target) = wrapper.get("target").and_then(Value::as_str) else {
        return Value::Null;
    };
    role_command_for(target, wrapper.get("input").unwrap_or(&Value::Null)).unwrap_or(Value::Null)
}
