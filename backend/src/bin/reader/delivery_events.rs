use super::participant_hooks::{Trigger, fingerprint};
use std::io::{self, Write};
#[path = "../../delivery_activity.rs"]
mod sql;
const WEBHOOK: &str =
    "with changed as (update private.webhook_queue set state=$3,lease_token=null,available_at=$4::text::timestamptz
       where id=$1::text::uuid and lease_token=$2::text::uuid and state='pending' and available_at>statement_timestamp() returning id), recorded as (
       insert into private.webhook_delivery_events(id,action,resource_id,created_at)
       select $5::text::uuid,$6,id,$7::text::timestamptz from changed where $5::text is not null
       on conflict(id) do nothing) select 1 from changed";

include!("../maintenance/auth_events/policy.rs");

pub(super) fn install(out: &mut impl Write, login: &str, push: bool) -> io::Result<()> {
    let (name, table, view, role, grantee, argument, states, queries) = if push {
        (
            "push",
            "private.notification_push_outbox",
            "relay_delivery_events",
            "current_user='service_role'::name and current_setting('role',true)='service_role'",
            "service_role".to_owned(),
            "push.delivery_",
            &["accepted", "failed", "suppressed", "uncertain"][..],
            &[sql::EXPIRED, sql::SUPPRESSED, sql::FINISHED][..],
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
            &[
                WEBHOOK,
                luminovia_backend::invoice_repository::webhook_finish_signature(),
            ][..],
        )
    };
    let mut signed = queries.to_vec();
    if push {
        signed.extend(luminovia_backend::invoice_repository::mail_worker::relay_signatures().push);
    }
    let eligible = format!("{role} and {}", fingerprint(&signed));
    // Pin only the legacy definition chain that registered delivery actions.
    // Never invoke the legacy audit policy during native provisioning.
    let actions = states
        .iter()
        .map(|s| format!("'{argument}{s}'"))
        .collect::<Vec<_>>()
        .join(",");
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
 select id,action,resource_id,created_at from private.administration_activity
 where session_user='{login}'::name and {eligible} and actor_id is null
 and action in ({actions}) and resource_id is not null with local check option;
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
