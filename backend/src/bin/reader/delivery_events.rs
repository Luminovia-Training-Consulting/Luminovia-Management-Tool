use super::participant_hooks::{Trigger, fingerprint};
use std::io::{self, Write};
#[path = "../../delivery_activity.rs"]
mod sql;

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
            &[sql::WEBHOOK][..],
        )
    };
    let eligible = format!("{role} and {}", fingerprint(queries));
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
    writeln!(
        out,
        r#"select (case when array[{actions}]::text[] <@ private.admin_audit_actions()
 and encode(sha256(convert_to(pg_get_functiondef('private.write_admin_activity(uuid,text,uuid,jsonb)'::regprocedure),'UTF8')),'hex')='e0d761efae1a3885aee8715edf105f48f29be0bd4917adec29c552d781dc5ee6'
 and encode(sha256(convert_to(pg_get_functiondef('private.project_administration_activity(uuid,uuid,text,uuid,jsonb,timestamptz)'::regprocedure),'UTF8')),'hex')='74aa0580547a27935def13ebc043d762e390ea105409877d872a8084059ad290'
 then '{login}' else '' end)::regrole;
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
