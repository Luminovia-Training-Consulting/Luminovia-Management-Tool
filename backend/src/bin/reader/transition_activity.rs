//! Claims and contact changes produce both a resource event and a specific
//! state event. Both projections admit the same compiled statement only.
use super::business_activity::sql;
use crate::participant_hooks::{Trigger, fingerprint};
use std::io::{self, Write};

type JournalSource<'a> = (&'a str, &'a str, &'a str, &'a str, &'a [&'a str]);

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let defaults = super::business_activity::statements_for(
        luminovia_backend::invoice_repository::class_activity_hooks(),
        "private.company_dispatch_settings",
    )?;
    let workspace_settings = super::business_activity::statement_for(
        luminovia_backend::invoice_repository::created_ws_edit_settings_hooks(),
        "private.course_workspace_settings",
    )?;
    let workspace_contact_update = super::business_activity::statement_for(
        luminovia_backend::invoice_repository::updated_ws_edit_settings_hooks(),
        "private.course_workspace_settings",
    )?;
    let hooks: &[JournalSource<'_>] = &[
        (
            "claim",
            "public.job_claims",
            "INSERT",
            "claim.confirmed",
            &[
                luminovia_backend::invoice_repository::AcademyWrite::Claim.signature(),
                sql::CREATED_ACADEMY_STAFF_CLAIM,
                sql::CREATED_ALLOCATE_CLAIMS,
                luminovia_backend::invoice_repository::JobCommand::Claim.signature(),
                sql::CREATED_IMPORT_CLAIMS,
                luminovia_backend::invoice_repository::IntakeWrite::Claim.signature(),
                sql::CREATED_PLAN_CAT_CLAIMS,
                luminovia_backend::invoice_repository::RecordedWrite::Claim.signature(),
            ],
        ),
        (
            "dispatch_contact",
            "private.company_dispatch_settings",
            "INSERT OR DELETE OR UPDATE OF contact_id",
            "company.dispatch_contact_changed",
            &[
                sql::CREATED_CLASS_WRITE_DEFAULTS,
                defaults[0],
                defaults[1],
                sql::REVIEWED_UPDATED_CLASS_WRITE_DEFAULTS,
            ],
        ),
        (
            "course_contact",
            "private.course_workspace_settings",
            "INSERT OR DELETE OR UPDATE OF contact_id",
            "course.contact_changed",
            &[
                sql::CREATED_OPERATIONAL_WORKSPACE,
                luminovia_backend::invoice_repository::CourseWrite::operational_signature(),
                sql::CREATED_CALENDAR_WORKSPACE,
                luminovia_backend::invoice_repository::CourseWrite::workspace_signature(),
                sql::CREATED_WS_EDIT_SETTINGS,
                workspace_settings,
                sql::UPDATED_WS_EDIT_SETTINGS,
                workspace_contact_update,
            ],
        ),
    ];
    let mut permitted = Vec::new();
    crate::delivery_events::verify_activity(out, login)?;
    for &(suffix, table, event, action, queries) in hooks {
        let signed = format!(
            "current_user='authenticated'::name and {}",
            fingerprint(queries)
        );
        permitted.push(format!("(action='{action}' and {signed})"));
        Trigger {
            name: &format!("administration_activity_{suffix}"),
            table,
            event: &format!("AFTER {event}"),
            original: "",
            args: "",
            function: "capture_activity_state",
            digest: "0f99bb489f2a803503c78c2901521b0ef6ea8dacd3c18a3a54c7d4ffa74602c3",
        }
        .install(out, login, &signed)?;
    }
    // All four claims omit status. Refuse a schema that would create an
    // unconfirmed claim or suppress one of the original audit labels.
    let allow = permitted.join(" or ");
    writeln!(
        out,
        r#"select (case when exists(select from pg_attribute a join pg_attrdef d on d.adrelid=a.attrelid and d.adnum=a.attnum
 where a.attrelid='public.job_claims'::regclass and a.attname='status'
 and pg_get_expr(d.adbin,d.adrelid)=$status$'confirmed'::text$status$)
 then '{login}' else '' end)::regrole;
create or replace view private.command_transitions with(security_barrier=true) as
 select actor_id,action,resource_id from private.administration_activity
 where session_user='{login}'::name and pg_trigger_depth()=0 and actor_id=auth.uid() and resource_id is not null
 and ({allow}) with local check option;
 revoke all on private.command_transitions from public,anon,authenticated,service_role;
 grant insert(actor_id,action,resource_id) on private.command_transitions to authenticated;"#
    )
}
