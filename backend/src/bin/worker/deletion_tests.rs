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
