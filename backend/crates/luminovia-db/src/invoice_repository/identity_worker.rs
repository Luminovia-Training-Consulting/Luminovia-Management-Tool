//! Internal accounts service only. One method per fresh SERIALIZABLE
//! transaction. Never expose this adapter to HTTP or deserialize an actor.
//! Installation comes from worker configuration and identity outcomes from
//! the trusted provider. Roll back on any error, commit before external I/O.
use super::{ReadError, parse_uuid_bytes};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};
mod academy;
mod dao;
mod execute {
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
                return claim_company_participant_invitation(tx, installation, &p.p_request_id)
                    .await;
            }
            "/rest/v1/rpc/finish_company_participant_invitation" => {
                let p: Finish = arguments(body).ok_or(BAD)?;
                finish_company_participant_invitation(
                    tx,
                    installation,
                    &p.p_request_id,
                    p.p_success,
                )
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
}
mod internal;
mod invitation_input {
    use serde_json::{Value, json};

    fn whitespace(c: char) -> bool {
        matches!(c,
        '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' |
        '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' |
        '\u{205f}' | '\u{3000}' | '\u{feff}')
    }
    fn trim_js(s: &str) -> &str {
        s.trim_matches(whitespace)
    }
    fn js_len(s: &str) -> usize {
        s.encode_utf16().count()
    }
    fn uuid(s: &str) -> bool {
        super::parse_uuid_bytes(s).is_ok()
    }
    fn email(s: &str) -> Option<String> {
        let value = trim_js(s);
        let (local, domain) = value.split_once('@')?;
        if local.is_empty() || domain.is_empty() || local.chars().any(|c| whitespace(c) || c == '@')
        {
            return None;
        }
        if !domain
            .char_indices()
            .any(|(i, c)| c == '.' && i > 0 && i + 1 < domain.len())
        {
            return None;
        }
        if domain.chars().any(|c| whitespace(c) || c == '@') {
            return None;
        }
        if js_len(value) > 254 {
            return None;
        }
        Some(value.to_lowercase())
    }
    fn object(value: &Value) -> Option<&serde_json::Map<String, Value>> {
        value.as_object()
    }
    fn allowed_keys(value: &serde_json::Map<String, Value>, allowed: &[&str]) -> bool {
        value.keys().all(|k| allowed.contains(&k.as_str()))
    }
    fn string(value: &Value) -> Option<&str> {
        value.as_str()
    }
    fn account(input: &Value) -> Option<Value> {
        let obj = object(input)?;
        if !allowed_keys(
            obj,
            &[
                "email",
                "display_name",
                "role",
                "organisation_id",
                "idempotency_key",
            ],
        ) {
            return None;
        }
        let address = email(string(obj.get("email")?)?)?;
        let display = match obj.get("display_name") {
            None => "",
            Some(v) => string(v)?,
        };
        if js_len(display) > 120 {
            return None;
        }
        let role = match obj.get("role") {
            None => "lecturer",
            Some(v) => string(v)?,
        };
        if !super::roles_input::ROLES.contains(&role) {
            return None;
        }
        let organisation = obj.get("organisation_id").unwrap_or(&Value::Null);
        if !organisation.is_null() && !uuid(string(organisation)?) {
            return None;
        }
        if role != "client" && !organisation.is_null() {
            return None;
        }
        let idem = string(obj.get("idempotency_key")?)?;
        if !uuid(idem) {
            return None;
        }
        Some(
            json!({"email":address,"display_name":trim_js(display),"role":role,"organisation_id":organisation,"idempotency_key":idem}),
        )
    }
    fn participant(input: &Value) -> Option<Value> {
        let obj = object(input)?;
        if !allowed_keys(
            obj,
            &[
                "email",
                "display_name",
                "organisation_id",
                "class_id",
                "idempotency_key",
            ],
        ) {
            return None;
        }
        let address = email(string(obj.get("email")?)?)?;
        let display = trim_js(string(obj.get("display_name")?)?);
        if display.is_empty() || js_len(display) > 120 {
            return None;
        }
        let organisation = string(obj.get("organisation_id")?)?;
        if !uuid(organisation) {
            return None;
        }
        let idem = string(obj.get("idempotency_key")?)?;
        if !uuid(idem) {
            return None;
        }
        let mut result = json!({"email":address,"display_name":display,"role":"participant","organisation_id":organisation,"idempotency_key":idem});
        if let Some(class) = obj.get("class_id") {
            let class = string(class)?;
            if !uuid(class) {
                return None;
            }
            result["class_id"] = json!(class);
        }
        Some(result)
    }
    pub(in crate::invoice_repository) fn lecturer(input: &Value) -> Option<Value> {
        let obj = object(input)?;
        if !allowed_keys(obj, &["email", "display_name", "idempotency_key"]) {
            return None;
        }
        let address = email(string(obj.get("email")?)?)?;
        let idem = string(obj.get("idempotency_key")?)?;
        if !uuid(idem) {
            return None;
        }
        let display = match obj.get("display_name") {
            None => "",
            Some(v) => string(v)?,
        };
        if js_len(display) > 120 {
            return None;
        }
        Some(json!({"email":address,"display_name":trim_js(display),"idempotency_key":idem}))
    }

    /// Academy placement is distinct from internal client membership. A retry
    /// takes only the address and request key, with the role loaded from storage.
    fn academy(kind: &str, input: &Value) -> Option<Value> {
        let mut fields = object(input)?.clone();
        let (mode, role, organisation, course) = match kind {
            "academy_retry" => {
                if !allowed_keys(&fields, &["email", "idempotency_key"]) {
                    return None;
                }
                (json!("invite"), json!("lecturer"), Value::Null, Value::Null)
            }
            "academy_company" => {
                let course = fields.remove("course_id")?;
                if !uuid(course.as_str()?) {
                    return None;
                }
                (json!("invite"), json!("participant"), Value::Null, course)
            }
            "academy" => {
                let mode = fields.remove("mode")?;
                let role = fields.remove("role")?;
                let organisation = fields.remove("organisation_id")?;
                if !matches!(mode.as_str()?, "invite" | "password") {
                    return None;
                }
                match role.as_str()? {
                    "participant" | "client" if uuid(organisation.as_str()?) => {}
                    "lecturer" | "management" if organisation.is_null() => {}
                    _ => return None,
                }
                (mode, role, organisation, Value::Null)
            }
            _ => return None,
        };
        let mut invitation = lecturer(&Value::Object(fields))?;
        if kind != "academy_retry" && invitation["display_name"].as_str()?.is_empty() {
            return None;
        }
        invitation["role"] = role;
        invitation["organisation_id"] = organisation;
        Some(json!({"mode":mode, "invitation":invitation, "course":course}))
    }

    /// Parse and normalize one of the invitation request bodies without side effects.
    pub fn normalize_invitation(body: &[u8]) -> Value {
        let Ok(value) = serde_json::from_slice::<Value>(body) else {
            return Value::Null;
        };
        normalize_invitation_value(&value)
    }

    /// Typed adapter for native worker callers. The byte entry point remains for
    /// existing IPC consumers, while policy is shared without a JSON round trip.
    pub fn normalize_invitation_value(value: &Value) -> Value {
        let Some(obj) = value.as_object() else {
            return Value::Null;
        };
        if obj.len() != 2 || !obj.contains_key("kind") || !obj.contains_key("input") {
            return Value::Null;
        }
        let (Some(kind), Some(input)) = (obj.get("kind").and_then(Value::as_str), obj.get("input"))
        else {
            return Value::Null;
        };
        match kind {
            "academy" | "academy_company" | "academy_retry" => academy(kind, input),
            "account" => account(input),
            "participant" => participant(input),
            "lecturer" => lecturer(input),
            _ => None,
        }
        .unwrap_or(Value::Null)
    }

    /// Resolve a direct creation without receiving any credentials. Participant
    /// placement belongs to the reservation, never to the Auth account payload.
    pub fn account_creation_input(body: &[u8]) -> Value {
        serde_json::from_slice::<Value>(body)
            .map(account_creation_input_value)
            .unwrap_or(Value::Null)
    }

    pub fn account_creation_input_value(input: Value) -> Value {
        creation(input).unwrap_or(Value::Null)
    }

    fn creation(mut envelope: Value) -> Option<Value> {
        if envelope.as_object()?.len() != 1 {
            return None;
        }
        let input = envelope.get_mut("input")?;
        let fields = input.as_object_mut()?;
        let class = fields.remove("class_id").unwrap_or(Value::Null);
        let company = if fields.get("role")?.as_str()? == "participant" {
            fields.remove("organisation_id").unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        if (!company.is_null() && !uuid(company.as_str()?))
            || (!class.is_null() && (company.is_null() || !uuid(class.as_str()?)))
        {
            return None;
        }
        let account = account(input)?;
        if account["display_name"].as_str()?.is_empty()
            || (account["role"] == "client" && account["organisation_id"].is_null())
        {
            return None;
        }
        Some(json!({"creation":account, "participantCompany":company,"class_id":class}))
    }
}
mod invitation_rejection {
    use serde_json::Value;

    /// Classify only explicit Auth invitation rejections; all other failures remain uncertain.
    pub fn invitation_rejection(body: &[u8]) -> Value {
        let Ok(value) = serde_json::from_slice::<Value>(body) else {
            return Value::Bool(false);
        };
        let Some(error) = value.as_object() else {
            return Value::Bool(false);
        };
        let status = error.get("status").and_then(Value::as_f64);
        let code = error.get("code").and_then(Value::as_str);
        Value::Bool(definite_rejection(status, code))
    }

    pub fn definite_rejection(status: Option<f64>, code: Option<&str>) -> bool {
        let definite_rate_rejection =
            status == Some(429.0) && code == Some("over_email_send_rate_limit");
        let definite_address_rejection = (status == Some(400.0) || status == Some(422.0))
            && matches!(
                code,
                Some("email_address_invalid") | Some("email_address_not_authorized")
            );
        definite_rate_rejection || definite_address_rejection
    }
}
mod mail_test_input {
    use serde::Deserialize;
    use serde_json::{Value, json};

    /// A test never takes a caller-selected destination. Only SMTP can send a
    /// message and its address comes from the authenticated account.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MailCheck {
        Smtp,
        SmtpToSelf,
        Imap,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Envelope {
        input: MailCheck,
    }

    // Serde's derived struct decoder also accepts positional arrays. Both
    // the IPC and public boundaries require a JSON object with unique keys.
    impl<'de> Deserialize<'de> for MailCheck {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            use serde::de::{Error, MapAccess, Visitor};
            struct Fields;
            impl<'de> Visitor<'de> for Fields {
                type Value = MailCheck;
                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("a mail check object")
                }
                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<MailCheck, A::Error> {
                    let mut protocol = None;
                    let mut send = false;
                    while let Some(key) = map.next_key::<String>()? {
                        match key.as_str() {
                            "protocol" if protocol.is_none() => {
                                protocol = Some(map.next_value::<String>()?)
                            }
                            "send_to_self" if !send && map.next_value::<bool>()? => send = true,
                            _ => return Err(A::Error::custom("unexpected mail option")),
                        }
                    }
                    match (protocol.as_deref(), send) {
                        (Some("smtp"), true) => Ok(MailCheck::SmtpToSelf),
                        (Some("smtp"), false) => Ok(MailCheck::Smtp),
                        (Some("imap"), false) => Ok(MailCheck::Imap),
                        _ => Err(A::Error::custom("invalid mail check")),
                    }
                }
            }
            d.deserialize_map(Fields)
        }
    }
    impl MailCheck {
        pub fn parse(body: &[u8]) -> Option<Self> {
            serde_json::from_slice(body).ok()
        }
        pub fn protocol(self) -> &'static str {
            match self {
                Self::Imap => "imap",
                Self::Smtp | Self::SmtpToSelf => "smtp",
            }
        }
    }

    /// The identity IPC wrapper uses exactly the same schema as HTTP.
    pub fn mail_test_input(body: &[u8]) -> Value {
        if !body.trim_ascii_start().starts_with(b"{") {
            return Value::Null;
        }
        match serde_json::from_slice::<Envelope>(body)
            .ok()
            .map(|v| v.input)
        {
            Some(MailCheck::SmtpToSelf) => json!({"protocol":"smtp","send_to_self":true}),
            Some(check) => json!({"protocol":check.protocol()}),
            None => Value::Null,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn http_and_ipc_agree_on_exact_mail_commands() {
            for (body, expected) in [
                (r#"{"protocol":"smtp"}"#, Some(MailCheck::Smtp)),
                (r#"{"protocol":"imap"}"#, Some(MailCheck::Imap)),
                (
                    r#"{"protocol":"smtp","send_to_self":true}"#,
                    Some(MailCheck::SmtpToSelf),
                ),
                (r#"{"protocol":"imap","send_to_self":true}"#, None),
                (r#"{"protocol":"smtp","send_to_self":null}"#, None),
                (r#"{"protocol":"smtp","send_to_self":false}"#, None),
                (
                    r#"{"protocol":"smtp","recipient":"other@example.org"}"#,
                    None,
                ),
                (r#"{"protocol":"imap","protocol":"smtp"}"#, None),
                (r#"{"protocol":"imap"},"input":{"protocol":"smtp"}"#, None),
                (r#"{"protocol":"pop3"}"#, None),
                (r#"["smtp"]"#, None),
            ] {
                assert_eq!(MailCheck::parse(body.as_bytes()), expected, "{body}");
                let ipc = format!(r#"{{"input":{body}}}"#);
                assert_eq!(
                    mail_test_input(ipc.as_bytes()),
                    expected.map_or(Value::Null, |_| serde_json::from_str(body).unwrap())
                );
            }
        }
    }
}
mod password;
mod placement;
mod profile_dao;
mod provision;
pub use profile_dao::identity_profile_signature;
mod reserve;
mod transition_dao;
pub use transition_dao::{identity_journal_signature, identity_transition_signatures};
mod roles_input {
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
        role_command_for(target, wrapper.get("input").unwrap_or(&Value::Null))
            .unwrap_or(Value::Null)
    }
}
pub use academy::{academy_reject_invitation_delivery, finish_academy_account};
pub use execute::{IDENTITY_WORKER_ROUTES, execute};
pub use internal::{
    claim_company_participant_invitation, complete_account_creation, complete_account_invitation,
    complete_account_invitation as complete_invitation, complete_invitation_delivery_failure,
    finish_company_participant_invitation,
};
pub(super) use invitation_input::lecturer as lecturer_input;
pub use invitation_input::{
    account_creation_input, account_creation_input_value, normalize_invitation,
    normalize_invitation_value,
};
pub use invitation_rejection::{definite_rejection, invitation_rejection};
pub use mail_test_input::{MailCheck, mail_test_input};
pub use reserve::reserve_academy_company_invitation;
pub use roles_input::role_command;

/// Fixed accounts invitation operations through the authenticated identity
/// socket. Account HTTP requests cannot choose a worker family or socket path.
#[cfg(target_os = "linux")]
pub async fn accounts_invitation_operation(
    key: &zeroize::Zeroizing<String>,
    name: &'static str,
    args: &Value,
) -> std::result::Result<Value, u16> {
    use crate::worker_ipc::{Client, Family};
    use std::{os::unix::fs::MetadataExt, path::Path, time::Duration};
    use tokio::time::Instant;
    const ERROR: u16 = 503;
    let op = match name {
        "complete_account_creation"
        | "claim_company_participant_invitation"
        | "finish_company_participant_invitation"
        | "reserve_academy_company_invitation"
        | "finish_academy_account"
        | "academy_reject_invitation_delivery"
        | "complete_invitation_delivery_failure" => name,
        "complete_invitation" | "complete_account_invitation" => "complete_invitation",
        _ => return Err(ERROR),
    };
    let dir = Path::new("/run/luminovia-edge/identity");
    let meta = tokio::fs::symlink_metadata(dir).await.map_err(|_| ERROR)?;
    if !meta.is_dir() || meta.mode() & 0o027 != 0 {
        return Err(ERROR);
    }
    let path = dir.join("identity.sock");
    let client = Client::new(key, &path, meta.uid(), Family::Identity).map_err(|_| ERROR)?;
    let start = Instant::now();
    let wait = Duration::from_secs(12);
    client
        .call(op, args, start, start + wait, wait, Ok)
        .await
        .map_err(|err| match err {
            crate::worker_ipc::Error::Declined(status) => status,
            _ => ERROR,
        })
}
type Tx<'a> = Transaction<'a, Postgres>;
type Result<T> = std::result::Result<T, ReadError>;
const DENIED: ReadError = ReadError::Denied;
const BAD: ReadError = ReadError::BadRequest;
const CONFLICT: ReadError = ReadError::Conflict;
const INVALID: ReadError = ReadError::Invalid;
fn uuid(s: &str) -> Result<String> {
    luminovia_domain::identifiers::uuid_lower(s).map_err(|_| BAD)
}

async fn begin(db: &mut PgConnection, installation: &str, op: &str, key: &str) -> Result<String> {
    let key = uuid(key)?;
    local_context!(&mut *db,
        "TimeZone" => @fixed: "UTC",
        "DateStyle" => @fixed: "ISO, YMD",
        "identity_installation" => uuid(installation)?,
        "identity_op" => op,
        "identity_request" => &key,
        "identity_invite" => if op=="invitation"{key.as_str()}else{""},
        "identity_actor" => "",
        "identity_user" => "",
        "identity_mail" => "",
        "identity_org" => "",
        "identity_course" => "",
    )
    .await?;
    crate::invoice_repository::row_dao::identity_pin()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if matches!(op, "academy" | "reserve") {
        super::academy::seat_revision::SeatWriter::Identity
            .advance(db)
            .await?;
    } else if matches!(op, "creation" | "invitation") {
        crate::invoice_repository::context_dao::Lock::key("portal-user-activation")
            .acquire(db)
            .await?;
    }
    Ok(key)
}
async fn context(
    db: &mut PgConnection,
    actor: &str,
    user: Option<&str>,
    org: Option<&str>,
    email: &str,
    course: Option<&str>,
) -> Result<()> {
    local_context!(db,
        "identity_actor" => uuid(actor)?,
        "identity_user" => user.map(uuid).transpose()?.unwrap_or_default(),
        "identity_org" => org.unwrap_or_default(),
        "identity_mail" => email,
        "identity_course" => course.unwrap_or_default(),
    )
    .await?;
    Ok(())
}
async fn company(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::row_dao::identity_org()
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn platform(db: &mut PgConnection) -> Result<()> {
    if !dao::lock(db, dao::Gate::Platform).await? {
        return Err(DENIED);
    }
    company(db).await
}
async fn class(db: &mut PgConnection, id: Option<&str>) -> Result<()> {
    if let Some(id) = id {
        crate::invoice_repository::row_dao::identity_class(id)
            .optional(db)
            .await?
            .ok_or(DENIED)?;
    }
    Ok(())
}

struct Authority {
    roles: Vec<String>,
    permissions: Vec<(String, String)>,
}
impl Authority {
    async fn lock(db: &mut PgConnection, actor: &str) -> Result<Self> {
        if !dao::lock(db, dao::Gate::Profile(actor)).await? {
            return Err(DENIED);
        }
        let roles = crate::invoice_repository::projection_dao::identity_roles_for_user_id(actor)
            .scalar_all(&mut *db)
            .await?;
        let permissions = crate::invoice_repository::projection_dao::identity_authority()
            .record_all(db)
            .await?;
        Ok(Self { roles, permissions })
    }
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|(_, p)| p == permission)
    }
    async fn client(&self, db: &mut PgConnection, actor: &str) -> Result<bool> {
        Ok(self.roles.iter().any(|r| r == "client")
            && dao::lock(db, dao::Gate::Client(actor)).await?)
    }
}
async fn assign(
    db: &mut PgConnection,
    user: &str,
    name: &str,
    role: &str,
    org: Option<&str>,
) -> Result<()> {
    if crate::invoice_repository::mutation_dao::update_identity_profile(&mut *db, user, name)
        .await?
        .rows_affected()
        != 1
    {
        return Err(DENIED);
    }
    // Updating display_name above locks the reserved profile before the grant.
    if role == "admin" {
        super::role_admission::administrator(db, user, super::role_admission::Channel::Identity)
            .await?;
    }
    password::before_grant(db, user).await?;
    dao::grant(db, user, role).await?;
    if role == "client"
        && let Some(org) = org
    {
        company(db).await?;
        if crate::invoice_repository::mutation_dao::update_identity_client(&mut *db, user)
            .await?
            .rows_affected()
            == 0
        {
            crate::invoice_repository::insert_dao::identity_client(db, user, org).await?;
        }
    }
    Ok(())
}
async fn audit(
    db: &mut PgConnection,
    actor: &str,
    event: &str,
    resource: &str,
    details: Value,
) -> Result<()> {
    transition_dao::audit(db, actor, event, resource, details.to_string()).await
}
async fn roles(db: &mut PgConnection, user: &str) -> Result<Vec<String>> {
    Ok(
        crate::invoice_repository::projection_dao::identity_roles_for_user_id(user)
            .scalar_all(db)
            .await?,
    )
}

/// Completion is intentionally narrower than the private identity worker.
/// No user-supplied path, worker family or RPC name is forwarded.
#[cfg(target_os = "linux")]
pub async fn finish_lecturer_invitation(
    key: &zeroize::Zeroizing<String>,
    delivered: bool,
    args: &serde_json::Value,
) -> std::result::Result<(), &'static str> {
    let op = if delivered {
        "complete_invitation"
    } else {
        "complete_invitation_delivery_failure"
    };
    let data = accounts_invitation_operation(key, op, args)
        .await
        .map_err(|_| "unavailable invitation completion")?;
    data.is_null()
        .then_some(())
        .ok_or("invalid invitation completion")
}
