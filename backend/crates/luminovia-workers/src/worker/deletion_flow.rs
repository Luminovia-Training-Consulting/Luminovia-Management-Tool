//! Account deletion route contract. Caller identity comes from the already
//! authenticated account session; plans and operation IDs remain opaque.
use super::{deletion_http::Service, uuid};
use serde_json::{Value, json};

pub(super) async fn handle(
    service: &Service,
    token: &str,
    method: &str,
    path: &str,
    query: &str,
    input: &Value,
) -> (u16, Value) {
    route(method, path, query, input, Session { service, token }).await
}

struct Session<'a> {
    service: &'a Service,
    token: &'a str,
}

trait Caller {
    async fn call(&self, name: &'static str, args: &Value) -> Result<Value, u16>;
}

impl Caller for Session<'_> {
    async fn call(&self, name: &'static str, args: &Value) -> Result<Value, u16> {
        self.service.operation(self.token, name, args).await
    }
}

// The caller and its credential are captured once by the transport. Only
// these fixed commands can cross the private removal boundary.
async fn route(
    method: &str,
    path: &str,
    query: &str,
    input: &Value,
    caller: impl Caller,
) -> (u16, Value) {
    let (name, args) = match (path, method) {
        ("access", "GET") => ("deletion_access", json!({})),
        ("operations", "GET") => ("deletion_operations", json!({})),
        ("resources", "GET") => {
            let Some(args) = resources(query) else {
                return mapped(400);
            };
            ("deletion_resources", args)
        }
        ("preview", "POST") => {
            if input.as_object().map(|m| m.len()) != Some(2)
                || !input["kind"].as_str().is_some_and(valid_kind)
                || !input["id"].as_str().is_some_and(uuid)
            {
                return mapped(400);
            }
            (
                "deletion_preview",
                json!({"p_kind":input["kind"],"p_id":input["id"]}),
            )
        }
        ("confirm", "POST" | "DELETE") => {
            if input.as_object().map(|m| m.len()) != Some(3)
                || !input["plan_id"].as_str().is_some_and(uuid)
                || !input["request_id"].as_str().is_some_and(uuid)
                || input["confirmation"] != "DELETE"
            {
                return mapped(400);
            }
            (
                "deletion_confirm",
                json!({"p_plan_id":input["plan_id"],"p_request_id":input["request_id"],"p_confirmation":"DELETE"}),
            )
        }
        ("access" | "operations" | "resources" | "preview" | "confirm", _) => {
            return (405, json!({"error":"method_not_allowed"}));
        }
        _ => {
            let Some(id) = path.strip_prefix("operations/") else {
                return (404, json!({"error":"not_found"}));
            };
            if method != "POST" {
                return (405, json!({"error":"method_not_allowed"}));
            }
            if !uuid(id) || !input.as_object().is_some_and(|obj| obj.is_empty()) {
                return mapped(400);
            }
            ("deletion_execution", json!({"p_operation_id":id}))
        }
    };
    let mut result = match caller.call(name, &args).await {
        Ok(value) => value,
        Err(status) => return mapped(status),
    };
    if !matches!(
        name,
        "deletion_confirm" | "deletion_execution" | "deletion_preview"
    ) {
        return (200, result);
    }
    if !valid_result(&result, name, &args) {
        return mapped(503);
    }
    if name == "deletion_preview" || result["status"] == "completed" {
        return (200, result);
    }
    if name == "deletion_execution" {
        return (202, result);
    }

    // Preserve the durable confirmation on a transport failure. A reply
    // for a different operation or target can never complete this request.
    let args = json!({"p_operation_id":result["operation_id"]});
    match caller.call("deletion_execution", &args).await {
        Err(403) => mapped(403),
        Err(_) => {
            result["status"] = json!("pending");
            (202, result)
        }
        Ok(done)
            if valid_result(&done, "deletion_execution", &args)
                && done["kind"] == result["kind"]
                && done["id"] == result["id"] =>
        {
            (
                if done["status"] == "completed" {
                    200
                } else {
                    202
                },
                done,
            )
        }
        Ok(_) => mapped(503),
    }
}

fn resources(query: &str) -> Option<Value> {
    let (mut kind, mut search, mut cursor, mut limit) = (None, None, None, None);
    for (name, value) in form_urlencoded::parse(query.trim_start_matches('?').as_bytes()) {
        let slot = match name.as_ref() {
            "kind" => &mut kind,
            "q" => &mut search,
            "cursor" => &mut cursor,
            "limit" => &mut limit,
            _ => continue,
        };
        // Preserve URLSearchParams.get semantics without retaining all pairs.
        slot.get_or_insert(value);
    }
    let kind = kind?;
    let search = search.unwrap_or_default();
    let limit = limit.as_deref().map_or(25.0, js_number);
    if !valid_kind(&kind)
        || search.encode_utf16().take(121).count() > 120
        || cursor.as_deref().is_some_and(|id| !uuid(id))
        || !(1.0..=100.0).contains(&limit)
        || limit.fract() != 0.0
    {
        return None;
    }
    Some(json!({"p_kind":kind,"p_query":search,"p_cursor":cursor,"p_limit":limit as i32}))
}

fn mapped(status: u16) -> (u16, Value) {
    match status {
        403 => (403, json!({"error":"permission_required"})),
        400 => (400, json!({"error":"invalid_request"})),
        409 => (409, json!({"error":"deletion_conflict"})),
        _ => (503, json!({"error":"deletion_unavailable"})),
    }
}

fn valid_kind(value: &str) -> bool {
    (1..=40).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
}

fn js_number(value: &str) -> f64 {
    let value = value.trim();
    if value.is_empty() {
        return 0.0;
    }
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        return u64::from_str_radix(hex, 16).map_or(f64::NAN, |n| n as f64);
    }
    if let Some(binary) = value
        .strip_prefix("0b")
        .or_else(|| value.strip_prefix("0B"))
    {
        return u64::from_str_radix(binary, 2).map_or(f64::NAN, |n| n as f64);
    }
    if let Some(octal) = value
        .strip_prefix("0o")
        .or_else(|| value.strip_prefix("0O"))
    {
        return u64::from_str_radix(octal, 8).map_or(f64::NAN, |n| n as f64);
    }
    value.parse().unwrap_or(f64::NAN)
}

fn valid_result(data: &Value, name: &str, args: &Value) -> bool {
    let Some(fields) = data.as_object() else {
        return false;
    };
    if !data["id"].as_str().is_some_and(uuid) || !data["kind"].as_str().is_some_and(valid_kind) {
        return false;
    }
    if name == "deletion_preview" {
        return data["plan_id"].as_str().is_some_and(uuid)
            && args["p_id"]
                .as_str()
                .is_some_and(|id| data["id"] == id.to_ascii_lowercase())
            && data["kind"] == args["p_kind"]
            && data["label"].is_string()
            && data["expires_at"].is_string()
            && data["counts"].is_object()
            && data["blockers"]
                .as_array()
                .is_some_and(|b| data["can_confirm"] == b.is_empty())
            && fields.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "plan_id"
                        | "id"
                        | "kind"
                        | "label"
                        | "counts"
                        | "blockers"
                        | "can_confirm"
                        | "expires_at"
                        | "contact_reassignment"
                        | "course_reference_links"
                )
            });
    }
    fields.len() == 4
        && data["operation_id"].as_str().is_some_and(uuid)
        && matches!(
            data["status"].as_str(),
            Some("pending" | "failed" | "completed")
        )
        && (name == "deletion_confirm"
            || (name == "deletion_execution"
                && args["p_operation_id"]
                    .as_str()
                    .is_some_and(|id| data["operation_id"] == id.to_ascii_lowercase())))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture<F>(F);
    impl<F: AsyncFn(&'static str, &Value) -> Result<Value, u16>> Caller for Fixture<F> {
        async fn call(&self, name: &'static str, args: &Value) -> Result<Value, u16> {
            (self.0)(name, args).await
        }
    }
    async fn route(
        method: &str,
        path: &str,
        query: &str,
        input: &Value,
        call: impl AsyncFn(&'static str, &Value) -> Result<Value, u16>,
    ) -> (u16, Value) {
        super::route(method, path, query, input, Fixture(call)).await
    }

    use std::cell::Cell;

    const ID: &str = "44444444-4444-4444-8444-444444444444";
    const KEY: &str = "55555555-5555-4555-8555-555555555555";
    const OP: &str = "66666666-6666-4666-8666-666666666666";

    fn confirm() -> Value {
        json!({"plan_id":ID,"request_id":KEY,"confirmation":"DELETE"})
    }
    fn receipt(status: &str) -> Value {
        json!({"operation_id":OP,"status":status,"kind":"document","id":ID})
    }

    #[tokio::test]
    async fn invalid_input_never_reaches_privileged_operations() {
        for (path, input) in [
            ("confirm", json!({"plan_id":ID,"request_id":KEY})),
            (
                "confirm",
                json!({"plan_id":ID,"request_id":KEY,"confirmation":"yes"}),
            ),
            (
                "confirm",
                json!({"plan_id":ID,"request_id":KEY,"confirmation":"DELETE","actor_id":ID}),
            ),
            ("preview", json!({"kind":"job","id":ID,"paths":[]})),
            ("operations/invalid", json!({})),
            (&format!("operations/{OP}"), json!({"paths":[]})),
        ] {
            assert_eq!(
                route("POST", path, "", &input, async |_, _| panic!("called"))
                    .await
                    .0,
                400
            );
        }
    }

    #[tokio::test]
    async fn list_filters_are_bounded_and_keep_the_first_query_value() {
        for query in [
            "kind=jobs;drop",
            "kind=job&limit=101",
            "kind=job&limit=1.1",
            "kind=job&cursor=forged",
            "kind=job&limit=NaN",
        ] {
            assert_eq!(
                route(
                    "GET",
                    "resources",
                    query,
                    &Value::Null,
                    async |_, _| panic!("called")
                )
                .await
                .0,
                400
            );
        }
        assert!(resources(&format!("kind=job&q={}", "🦀".repeat(61))).is_none());
        assert_eq!(
            route(
                "GET",
                "resources",
                "kind=job&kind=account&q=My+Course",
                &Value::Null,
                async |name, args| {
                    assert_eq!(name, "deletion_resources");
                    assert_eq!(
                        args,
                        &json!({"p_kind":"job","p_query":"My Course","p_cursor":null,"p_limit":25})
                    );
                    Ok(json!({"items":[],"next_cursor":null}))
                }
            )
            .await
            .0,
            200
        );
    }

    #[tokio::test]
    async fn confirmation_uses_issued_operation_and_retains_a_pending_receipt_on_outage() {
        for (execution, expected) in [
            (Ok(receipt("completed")), (200, receipt("completed"))),
            (Ok(receipt("pending")), (202, receipt("pending"))),
            (Err(503), (202, receipt("pending"))),
            (Err(403), mapped(403)),
        ] {
            let calls = Cell::new(0);
            let result = route("DELETE", "confirm", "", &confirm(), async |name, args| {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    assert_eq!(name, "deletion_confirm");
                    assert_eq!(
                        args,
                        &json!({"p_plan_id":ID,"p_request_id":KEY,"p_confirmation":"DELETE"})
                    );
                    return Ok(receipt("pending"));
                }
                assert_eq!(name, "deletion_execution");
                assert_eq!(args, &json!({"p_operation_id":OP}));
                execution.clone()
            })
            .await;
            assert_eq!(calls.get(), 2);
            assert_eq!(result, expected);
        }
    }

    #[tokio::test]
    async fn completed_retries_do_not_repeat_cleanup() {
        let result = route("POST", "confirm", "", &confirm(), async |name, _| {
            assert_eq!(name, "deletion_confirm");
            Ok(receipt("completed"))
        })
        .await;
        assert_eq!(result, (200, receipt("completed")));
        let result = route(
            "POST",
            &format!("operations/{OP}"),
            "",
            &json!({}),
            async |name, args| {
                assert_eq!(name, "deletion_execution");
                assert_eq!(args, &json!({"p_operation_id":OP}));
                Ok(receipt("completed"))
            },
        )
        .await;
        assert_eq!(result, (200, receipt("completed")));
    }

    #[tokio::test]
    async fn foreign_or_malformed_receipts_cannot_acknowledge_cleanup() {
        for (field, wrong) in [
            ("id", KEY),
            ("operation_id", KEY),
            ("kind", "job"),
            ("status", "unknown"),
            ("extra", "secret"),
        ] {
            let result = route("POST", "confirm", "", &confirm(), async |name, _| {
                if name == "deletion_confirm" {
                    return Ok(receipt("pending"));
                }
                let mut value = receipt("completed");
                value[field] = json!(wrong);
                Ok(value)
            })
            .await;
            assert_eq!(result, mapped(503));
        }
    }

    #[tokio::test]
    async fn preview_rejects_mismatched_target_and_handles_authority_loss() {
        let input = json!({"kind":"job","id":ID});
        for status in [400, 403, 409, 503] {
            assert_eq!(
                route("POST", "preview", "", &input, async |_, _| Err(status)).await,
                mapped(status)
            );
        }
        let mut preview = json!({"kind":"job","id":ID,"plan_id":OP,"label":"title","expires_at":"2027-01-01","counts":{},"blockers":[],"can_confirm":true});
        for expected in [200, 503] {
            let response = route("POST", "preview", "", &input, async |name, args| {
                assert_eq!(name, "deletion_preview");
                assert_eq!(args, &json!({"p_kind":"job","p_id":ID}));
                Ok(preview.clone())
            })
            .await;
            assert_eq!(response.0, expected);
            preview["id"] = json!(KEY);
        }
    }
}
