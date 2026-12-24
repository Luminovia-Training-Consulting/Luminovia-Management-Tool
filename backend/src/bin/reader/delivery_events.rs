use super::participant_hooks::{Trigger, worker_fingerprint};
use crate::participant_hooks::{signed_worker, worker_session};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use std::io::{self, Write};
const PUSH_PINS: &[&str] = &[
    "323322292cd21d2b6e90039262d13038f52f1df5a9c0767f42a233153f1d14dc",
    "a43a22546ffd49490f0866bfc564448f4ae967a1b18238e7f59d6dc810d04597",
    "917987a8c28a273cbfa8c9b2cf1577472fb0fd2e63dc300a0725805e9f60c9fd",
];
const WEBHOOK_PINS: &[&str] = &["54a5bad0f18eb4f8900776d56ee3a8992501618cf8529e46bfb1bf786cc2162f"];

include!("../../../crates/luminovia-ops/src/maintenance/auth_events/policy.rs");

pub(super) fn install(out: &mut impl Write, login: &str, push: bool) -> io::Result<()> {
    let (name, table, view, role, grantee, argument, states) = if push {
        (
            "push",
            "private.notification_push_outbox",
            "relay_delivery_events",
            "current_user='service_role'::name and current_setting('role',true)='service_role'",
            "service_role".to_owned(),
            "push.delivery_",
            &["accepted", "failed", "suppressed", "uncertain"][..],
        )
    } else {
        (
            "webhook",
            "private.company_course_webhook_deliveries",
            "webhook_delivery_events",
            "current_user=session_user",
            format!(r#""{login}""#),
            "webhook.delivery_",
            &["delivered", "failed", "cancelled"][..],
        )
    };
    let eligible = format!("{role} and {}", delivery_fingerprint(push));
    // Pin only the legacy definition chain that registered delivery actions.
    // Never invoke the legacy audit policy during native provisioning.
    let actions = states.iter().map(|state| format!("{argument}{state}"));
    let signed = if push {
        signed_worker(
            PUSH_PINS,
            &luminovia_backend::invoice_repository::mail_worker::relay_signatures().push,
        )
    } else {
        signed_worker(
            WEBHOOK_PINS,
            &[luminovia_backend::invoice_repository::webhook_finish_signature()],
        )
    };
    let rows = Query::select()
        .columns(["id", "action", "resource_id", "created_at"])
        .from(("private", "administration_activity"))
        .and_where(worker_session(login, push))
        .and_where(signed)
        .and_where(Expr::col("actor_id").is_null())
        .and_where(Expr::col("action").is_in(actions))
        .and_where(Expr::col("resource_id").is_not_null())
        .to_string(PostgresQueryBuilder);
    let list = states
        .iter()
        .map(|s| format!("'{s}'::text"))
        .collect::<Vec<_>>()
        .join(", ");
    let original =
        format!("((old.state IS DISTINCT FROM new.state) AND (new.state = ANY (ARRAY[{list}])))");
    verify_activity(out, login)?;
    writeln!(
        out,
        r#"
create or replace view private.{view} with(security_barrier=true) as
 {rows} with local check option;
 revoke all on private.{view} from public,anon,authenticated,service_role;
 grant insert(id,action,resource_id,created_at),select(id) on private.{view} to {grantee};"#
    )?;
    Trigger {
        table,
        event: "AFTER UPDATE OF state",
        name: &format!("administration_activity_{name}"),
        function: "capture_delivery_activity",
        args: &format!("'{argument}'"),
        digest: "f5aad542b95c886908e57af8c9a83cc359cf7ef52be1d42af7b431865098a599",
        original: &original,
    }
    .install(out, login, &eligible)
}

fn delivery_fingerprint(push: bool) -> String {
    if push {
        worker_fingerprint(
            PUSH_PINS,
            &luminovia_backend::invoice_repository::mail_worker::relay_signatures().push,
        )
    } else {
        worker_fingerprint(
            WEBHOOK_PINS,
            &[luminovia_backend::invoice_repository::webhook_finish_signature()],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_delivery_pins_remain_scoped_and_ordered() {
        for (push, own, other, view) in [
            (true, PUSH_PINS, WEBHOOK_PINS, "relay_delivery_events"),
            (false, WEBHOOK_PINS, PUSH_PINS, "webhook_delivery_events"),
        ] {
            let mut output = Vec::new();
            install(&mut output, "test_delivery", push).unwrap();
            let sql = String::from_utf8(output).unwrap();
            assert!(sql.contains(&format!("create or replace view private.{view}")));
            let gate = delivery_fingerprint(push);
            assert!(sql.contains(&gate));
            let mut rest = gate.as_str();
            for &pin in own {
                rest = rest.split_once(pin).expect("ordered legacy delivery pin").1;
            }
            assert!(other.iter().all(|&pin| !sql.contains(pin)));
        }
    }
}
