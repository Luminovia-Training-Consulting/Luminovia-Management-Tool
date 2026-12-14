//! Reuse the operational room boundary. Learners can only see their own
//! active participant-course memberships, never general rooms or DMs.
use super::Projection;

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "reader_chat_scope",
        r#"select id from private.reader_task_rooms
        union all
        select p.room_id from private.reader_chat_peers p
        join private.reader_identity i on i.id=p.user_id and i.participant"#,
    ),
    Projection::new(
        "messaging_rooms",
        r#"select r.id,r.kind,r.title,r.description,r.settings_version,
        r.owner_id=auth.uid() as owned,r.retention_hours,r.retention_version,
        m.pinned,m.pinned_rank,m.personal_archived
        from private.reader_chat_scope s join public.chat_rooms r on r.id=s.id
        join public.chat_members m on m.room_id=r.id and m.user_id=auth.uid() and m.removed_at is null"#,
    ),
    Projection::new(
        "messaging_members",
        r#"select m.room_id,m.user_id,p.display_name,m.joined_at,p.active,
        p.id=auth.uid() as own,
        exists(select from public.user_roles u where u.user_id=p.id
            and u.role in ('owner','admin','lecturer','senior_lecturer')) as general_staff,
        exists(select from public.user_roles u where u.user_id=p.id and u.role='management') as management
        from private.reader_chat_scope s join public.chat_members m on m.room_id=s.id
        join public.profiles p on p.id=m.user_id where m.removed_at is null"#,
    ),
    Projection::new(
        "messaging_contacts",
        r#"select p.id,p.display_name,u.role from public.profiles p
        join public.user_roles u on u.user_id=p.id
        where p.active and p.id<>auth.uid() and (select operational from private.reader_identity)
        and case when exists(select from private.reader_roles where role='client') then
            not exists(select from public.user_roles where user_id=p.id and role='client')
            and exists(select from private.reader_chat_history h where h.client_id=auth.uid() and h.lecturer_id=p.id)
        when exists(select from public.user_roles where user_id=p.id and role='client') then
            exists(select from private.reader_chat_history h where h.client_id=p.id and h.lecturer_id=auth.uid())
        else (exists(select from private.reader_roles where role in ('admin','owner','management','senior_lecturer','lecturer'))
            and exists(select from public.user_roles where user_id=p.id and role in ('admin','owner','management','senior_lecturer','lecturer')))
            or exists(select from private.reader_chat_peers a join private.reader_chat_peers b using(room_id)
                where a.user_id=auth.uid() and b.user_id=p.id)
        end"#,
    ),
    Projection::new(
        "messaging_retention",
        r#"select d.hours,d.version,
        exists(select from private.reader_roles r join public.role_permissions rp on rp.role=r.role
            where r.role in ('owner','admin') and rp.permission='users.manage') as administrator,
        exists(select from private.reader_grants where permission='chat.moderate') as moderator
        from private.chat_retention_default d where (select operational from private.reader_identity)"#,
    ),
    Projection::new(
        "messaging_positions",
        r#"select m.room_id,m.id,m.created_at from public.messages m
        join private.reader_chat_scope s on s.id=m.room_id
        where current_setting('request.path',true)='/rpc/mark_chat_read'"#,
    ),
    Projection::new(
        "messaging_pin_ranks",
        r#"select pinned_rank from public.chat_members where user_id=auth.uid() and pinned
        and current_setting('request.path',true)='/rpc/set_chat_pin'"#,
    ),
];

pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    const OWN: &str = "user_id=auth.uid() and removed_at is null and room_id in(select id from private.reader_chat_scope)";
    c.install(
        "messaging_write_",
        "current_setting('request.path',true)='/rpc/set_chat_personal_archive'",
        &[
            (
                "profile",
                "id",
                "public.profiles",
                "id=auth.uid() and active",
                "select,update(id)",
            ),
            (
                "archives",
                "room_id,personal_archived",
                "public.chat_members",
                OWN,
                "select,update(personal_archived)",
            ),
        ],
    )?;
    c.install(
        "messaging_write_",
        "current_setting('request.path',true) in ('/rpc/set_chat_pin','/rpc/move_chat_pin')",
        &[(
            "pins",
            "room_id,pinned,pinned_rank",
            "public.chat_members",
            OWN,
            "select,update(pinned,pinned_rank)",
        )],
    )?;
    c.install("messaging_write_", "current_setting('request.path',true) in ('/rpc/mark_chat_unread','/rpc/clear_chat_manual_unread','/rpc/mark_chat_read')", &[
        ("markers","room_id,manual_unread_at","public.chat_members",OWN,"select,update(manual_unread_at)"),
    ])?;
    c.install(
        "messaging_write_",
        "current_setting('request.path',true)='/rpc/mark_chat_read'",
        &[(
            "positions",
            "room_id,last_read_at,last_read_message_id,muted",
            "public.chat_members",
            OWN,
            "select,update(last_read_at,last_read_message_id,muted)",
        )],
    )
}
