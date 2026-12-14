//! General chat is internal and operational only. Course chat uses its own
//! routes for Academy and participant identities.
use super::Projection;

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "reader_chat_scope",
        r#"select id from private.reader_task_rooms
        where exists(select from private.installation_identity where edition='internal')"#,
    ),
    Projection::new(
        "messaging_courses",
        r#"select room.id,j.id as job_id,j.title as job_title,customer.customer_name,
        r.id as run_id,t.title as course_title,o.id as company_id,o.name as company_name
        from private.reader_chat_scope s join public.chat_rooms room on room.id=s.id
        left join public.jobs j on j.id=room.job_id and j.id in(select id from private.reader_visible_jobs)
        left join public.jobs customer on customer.id=j.id and j.id in(select id from private.reader_customer_jobs)
        left join public.course_runs r on r.id=coalesce(room.course_run_id,j.course_run_id) and (
            exists(select from private.reader_grants where permission='courses.manage')
            or exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id)
            or (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
              and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
              and exists(select from public.jobs a join public.job_claims c on c.job_id=a.id
                where a.course_run_id=r.id and c.lecturer_id=auth.uid() and c.status='confirmed')))
        left join public.course_templates t on t.id=r.template_id
        left join public.organisations o on o.id=r.organisation_id and r.id in(select id from private.reader_customer_runs)
        where room.kind in ('participant_course','lecturer_course')"#,
    ),
    Projection::new(
        "messaging_companies",
        r#"select room.id,o.id as company_id,o.name from private.reader_chat_scope s
        join public.chat_rooms room on room.id=s.id and room.kind='dm'
        join public.chat_members m on m.room_id=room.id and m.removed_at is null and m.user_id<>auth.uid()
        join public.profiles p on p.id=m.user_id and p.active
        join public.user_roles u on u.user_id=p.id and u.role='client'
        join public.client_organisation_memberships c on c.user_id=p.id and c.removed_at is null
        join public.organisations o on o.id=c.organisation_id and o.archived_at is null
        where exists(select from private.reader_grants where permission='users.roles.manage')
           or exists(select from private.dashboard_memberships d where d.organisation_id=o.id)"#,
    ),
    Projection::new(
        "messaging_message_keys",
        r#"select m.id,m.room_id,m.deleted_at from public.messages m
        join private.reader_chat_scope s on s.id=m.room_id
        where current_setting('request.path',true) in ('/rpc/hide_chat_message','/rpc/clear_personal_chat','/rpc/react_to_message')"#,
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
        where exists(select from private.installation_identity where edition='internal') and p.active and p.id<>auth.uid() and (select operational from private.reader_identity)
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
    c.install("messaging_write_", "current_setting('request.path',true)='/rpc/create_dm'", &[
        ("dm","id,kind,dm_key","public.chat_rooms",
         "kind='dm' and dm_key=current_setting('luminovia.chat_pair',true)
         and exists(select from private.messaging_contacts p where p.id=nullif(current_setting('luminovia.chat_peer',true),'')::uuid
            and dm_key in (auth.uid()::text||':'||p.id::text,p.id::text||':'||auth.uid()::text))",
         "select,insert(kind,dm_key)"),
        ("pair","room_id,user_id","public.chat_members",
         "room_id in(select id from private.messaging_write_dm)
          and user_id in (auth.uid(),nullif(current_setting('luminovia.chat_peer',true),'')::uuid)",
         "insert"),
    ])?;
    c.install("messaging_write_", "current_setting('request.path',true)='/rpc/ensure_general_chat'
        and exists(select from private.reader_roles where role in ('owner','admin','lecturer','senior_lecturer'))", &[
        ("general","id,kind,title","public.chat_rooms","kind='general'","select,insert(kind,title)"),
        ("lounge","room_id,user_id,removed_at","public.chat_members",
         "user_id=auth.uid() and room_id in(select id from private.messaging_write_general)",
         "select,insert(room_id,user_id),update(removed_at)"),
    ])?;
    c.install("messaging_write_", "current_setting('request.path',true)='/rpc/update_chat_group_settings'", &[
        ("manager","id","public.profiles","id=auth.uid() and active","select,update(id)"),
        ("settings","id,title,description,settings_version","public.chat_rooms",
         "id in(select id from private.reader_chat_scope) and kind in ('topic','participant_course','lecturer_course')
         and (owner_id=auth.uid() or (kind in ('participant_course','lecturer_course')
         and exists(select from private.reader_grants where permission='courses.manage')))",
         "select,update(title,description,settings_version)"),
        ("settings_log","actor_id,action,resource_id,details","public.audit_events",
         "actor_id=auth.uid() and action='chat.settings_updated' and resource_id in(select id from private.messaging_write_settings)","insert"),
    ])?;
    c.install("messaging_write_", "current_setting('request.path',true)='/rpc/set_chat_retention_policy'", &[
        ("default","hours,version","private.chat_retention_default",
         "exists(select from private.messaging_retention where administrator)","select,update(hours,version)"),
        ("retention","id,retention_hours,retention_version","public.chat_rooms",
         "id in(select id from private.reader_chat_scope) and exists(select from private.messaging_retention a
             where a.administrator or (kind<>'dm' and (owner_id=auth.uid() or a.moderator)))",
         "select,update(retention_hours,retention_version)"),
        ("retention_log","actor_id,action,resource_id,details","public.audit_events",
         "actor_id=auth.uid() and action='chat.retention.updated' and
          ((resource_id is null and exists(select from private.messaging_write_default))
            or resource_id in(select id from private.messaging_write_retention))","insert"),
    ])?;
    c.install("messaging_write_", "current_setting('request.path',true)='/rpc/react_to_message'", &[
        ("reaction","message_id,user_id,emoji,removed_at","public.message_reactions",
         "user_id=auth.uid() and message_id in(select id from private.messaging_message_keys where deleted_at is null)",
         "select,insert,update(removed_at)"),
    ])?;
    c.install("messaging_write_", "current_setting('request.path',true) in ('/rpc/clear_personal_chat','/rpc/hide_chat_message')", &[
        ("hidden","message_id,user_id","private.chat_hidden_messages",
         "user_id=auth.uid() and message_id in(select id from private.messaging_message_keys k where
           current_setting('luminovia.chat_effect_write',true) is distinct from 'rust-v1'
           or (current_setting('request.path',true)='/rpc/hide_chat_message' and current_setting('luminovia.chat_effect',true)='hide'
               and k.id=nullif(current_setting('luminovia.chat_effect_target',true),'')::uuid)
           or (current_setting('request.path',true)='/rpc/clear_personal_chat' and current_setting('luminovia.chat_effect',true)='clear'
               and k.room_id=nullif(current_setting('luminovia.chat_effect_target',true),'')::uuid))","select,insert"),
        ("generation","room_id,hidden_generation","public.chat_members",OWN,"select,update(hidden_generation)"),
    ])?;
    c.install("messaging_write_", "current_setting('request.path',true)='/rpc/clear_personal_chat'", &[
        ("clear","room_id,personal_history_cleared,personal_archived,pinned,pinned_rank,manual_unread_at,hidden_generation","public.chat_members",
        OWN,"select,update(personal_history_cleared,personal_archived,pinned,pinned_rank,manual_unread_at,hidden_generation)"),
    ])?;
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
