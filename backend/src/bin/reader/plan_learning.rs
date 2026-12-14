//! Private links and notes are available only while locking the original
//! row. A plan snapshot contains the editable fields and native revision.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "plan_learning_scope",
        r#"select a.id,
 nullif(current_setting('luminovia.plan_learning_target',true),'')::uuid as target,
 exists(select from private.reader_grants where permission='organisations.manage') as contacts
 from private.reader_identity a where a.operational
 and (select edition='internal' from private.reader_installation)
 and current_setting('request.path',true)='/rpc/platform_json_plan'
 and exists(select from private.reader_roles where role in ('owner','admin','management'))"#,
    ),
    Projection::new(
        "plan_learning_class",
        r#"select c.id,c.organisation_id,c.name,c.xmin::text as revision
 from private.plan_learning_scope a join private.course_classes c on c.id=a.target
 join private.class_directory d on d.id=c.organisation_id and d.enabled"#,
    ),
    Projection::new(
        "plan_learning_contact",
        r#"select c.id,c.organisation_id,c.name,c.position,c.email,c.phone,c.archived_at,c.xmin::text as revision
 from private.plan_learning_scope a join public.organisation_contacts c on c.id=a.target and a.contacts"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install(
        "plan_learning_lock_",
        "exists(select from private.plan_learning_scope)",
        &[
            (
                "class",
                "id,organisation_id,meeting_url",
                "private.course_classes",
                "id in(select id from private.plan_learning_class)",
                "select,update(id)",
            ),
            (
                "contact",
                "id,organisation_id,notes",
                "public.organisation_contacts",
                "id in(select id from private.plan_learning_contact)",
                "select,update(id)",
            ),
        ],
    )
}
