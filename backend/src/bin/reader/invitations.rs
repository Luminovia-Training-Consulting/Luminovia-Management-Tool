//! An organizer may manage the recipients of the current event revision.
//! Everyone else can access only their own invitations and replies.
use super::{
    Projection,
    commands::{Commands, Definition},
};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "invite_actor",
        r#"select a.id,exists(select from private.reader_grants where permission='courses.manage') as manager
        from private.personal_capabilities a cross join private.reader_installation i where i.edition='internal'"#,
    ),
    Projection::new(
        "invite_events",
        r#"select e.id,e.version,e.starts_at,e.ends_at,e.title,e.time_zone from public.global_events e
        cross join private.invite_actor a where e.published and e.archived_at is null and (a.manager or exists(
        select from private.global_event_invitations r where r.event_id=e.id and r.event_version=e.version and r.recipient_id=a.id and not r.withdrawn))"#,
    ),
    Projection::new(
        "invite_people",
        r#"select p.id,p.luminovia_user_id as code,p.display_name,p.active,
        exists(select from public.user_roles where user_id=p.id and role in ('owner','admin','management','lecturer','senior_lecturer','client')) as eligible
        from public.profiles p where (select manager from private.invite_actor)"#,
    ),
    Projection::new(
        "invite_roster",
        r#"select r.event_id,r.event_version,r.recipient_id,r.revision,r.response,r.withdrawn
        from private.global_event_invitations r join private.invite_events e on e.id=r.event_id and e.version=r.event_version
        cross join private.invite_actor a where a.manager or (r.recipient_id=a.id and not r.withdrawn)"#,
    ),
];
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let defs:&[Definition]=&[
        ("edit","event_id,event_version,recipient_id,invited_by,revision,withdrawn,response","private.global_event_invitations",
            "(select manager from private.invite_actor) and exists(select from private.invite_events e where e.id=event_id and e.version=event_version)",
            "select,insert(event_id,event_version,recipient_id,invited_by),update(withdrawn,response,invited_by,revision)"),
        ("reply","event_id,event_version,recipient_id,response,revision","private.global_event_invitations",
            "recipient_id=auth.uid() and not withdrawn and exists(select from private.invite_events e where e.id=event_id and e.version=event_version)",
            "select,update(response,revision)"),
        ("notice","user_id,kind,resource_id,created_at,read_at,id","public.notifications",
            "kind='calendar_invitation' and (select manager from private.invite_actor) and exists(
                select from private.invite_roster r where r.recipient_id=notifications.user_id and r.event_id=resource_id and not r.withdrawn)",
            "select,insert(user_id,kind,resource_id),update(read_at,created_at)"),
        ("seen","resource_id,read_at","public.notifications","kind='calendar_invitation' and user_id=auth.uid()","select,update(read_at)"),
    ];
    access.install("invite_", "exists(select from private.invite_actor)", defs)
}
