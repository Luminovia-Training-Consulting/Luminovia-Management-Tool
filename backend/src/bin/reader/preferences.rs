//! Keep the self-service views independent of all staff-wide projections.
use super::{
    Projection,
    commands::{Commands, Definition},
};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "personal_attention",
        r#"select a.enabled,a.starts_minute,a.ends_minute,a.time_zone,a.version,
    p.time_zone as default_zone from private.reader_identity i join public.profiles p on p.id=i.id
    left join private.attention_preferences a on a.user_id=i.id where i.operational or i.participant"#,
    ),
    Projection::new(
        "personal_capabilities",
        r#"select p.id,
        exists(select from private.reader_grants where permission='availability.read_shared') as shared,
        exists(select from private.reader_roles where role in ('lecturer','senior_lecturer','admin','owner','management')) as staff
        from private.reader_identity p where p.operational"#,
    ),
    Projection::new(
        "personal_notifications",
        r#"select chat,forum,job_updates,reminders,events,invoices,version,
        delivery_channels,delivery_channels_version from private.notification_preferences
        where user_id=(select id from private.personal_capabilities)"#,
    ),
    Projection::new(
        "personal_colors",
        r#"select personal_event_color,assignment_event_color,customer_event_color,version
        from private.calendar_color_preferences where user_id=(select id from private.personal_capabilities)"#,
    ),
    Projection::new(
        "personal_availability",
        r#"select id,user_id,kind,starts_at,ends_at,time_zone,notes,share_with_management,version,created_at,updated_at
        from public.lecturer_availability where user_id=(select id from private.personal_capabilities)"#,
    ),
    Projection::new(
        "personal_shared",
        r#"select a.id,a.user_id,p.display_name,a.kind,a.starts_at,a.ends_at,a.time_zone
        from public.lecturer_availability a join public.profiles p on p.id=a.user_id and p.active
        where a.share_with_management and (select shared from private.personal_capabilities)
        and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer','admin','owner','management'))"#,
    ),
];
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let defs: &[Definition] = &[
        (
            "attention",
            "user_id,enabled,starts_minute,ends_minute,time_zone,version,updated_at",
            "private.attention_preferences",
            "user_id=auth.uid()",
            "select,insert(user_id,enabled,starts_minute,ends_minute,time_zone),update(enabled,starts_minute,ends_minute,time_zone,version,updated_at)",
        ),
        (
            "notifications",
            "chat,forum,job_updates,reminders,events,invoices,version,updated_at,last_refresh_at,delivery_channels,delivery_channels_version",
            "private.notification_preferences",
            "user_id=auth.uid()",
            "select,update",
        ),
        (
            "colors",
            "user_id,personal_event_color,assignment_event_color,customer_event_color,version,updated_at",
            "private.calendar_color_preferences",
            "user_id=auth.uid()",
            "select,insert,update(personal_event_color,assignment_event_color,customer_event_color,version,updated_at)",
        ),
        (
            "availability",
            "id,user_id,kind,starts_at,ends_at,time_zone,notes,share_with_management,version,updated_at",
            "public.lecturer_availability",
            "user_id=auth.uid()",
            "select,insert(id,user_id,kind,starts_at,ends_at,time_zone,notes,share_with_management),update(kind,starts_at,ends_at,time_zone,notes,share_with_management,version,updated_at),delete",
        ),
        (
            "events",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            "actor_id=auth.uid() and action in ('availability.created','availability.updated','availability.removed')",
            "insert",
        ),
    ];
    access.install(
        "personal_write_",
        "exists(select from private.personal_capabilities)",
        defs,
    )
}
