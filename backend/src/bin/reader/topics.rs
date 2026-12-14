//! Group visibility is separate from pending invitation visibility. Only an
//! active owner who is still a member can supply an actionable invitation.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "reader_chat_topic_staff",
        r#"select p.id,p.display_name from public.profiles p
        where p.active and exists(select from public.user_roles u where u.user_id=p.id
        and u.role in ('owner','admin','management','lecturer','senior_lecturer'))"#,
    ),
    Projection::new(
        "topics_actor",
        r#"select i.id,exists(select from private.reader_chat_topic_staff s where s.id=i.id) staff,
        exists(select from private.reader_grants where permission='courses.manage') manager
        from private.reader_identity i where i.operational and exists(select from private.installation_identity where edition='internal')"#,
    ),
    Projection::new(
        "topics_rooms",
        r#"select r.id,r.kind,r.owner_id,r.invitation_only,r.course_run_id
        from private.reader_chat_scope s join public.chat_rooms r on r.id=s.id
        where r.kind in ('topic','participant_course','lecturer_course') and exists(select from private.topics_actor)"#,
    ),
    Projection::new(
        "reader_chat_topic_managed",
        r#"select r.* from private.topics_rooms r cross join private.topics_actor a
        where r.owner_id=a.id or (r.kind in ('participant_course','lecturer_course') and a.manager)"#,
    ),
    Projection::new(
        "topics_sent",
        r#"select i.id,i.room_id,i.invitee_id,p.display_name,i.created_at
        from private.chat_topic_invitations i join private.reader_chat_topic_managed r on r.id=i.room_id and r.kind='topic'
        join private.reader_chat_topic_staff p on p.id=i.invitee_id where i.status='pending' and i.inviter_id=auth.uid()"#,
    ),
    Projection::new(
        "reader_chat_topic_received",
        r#"select i.id,i.room_id,i.inviter_id,i.status,r.title,p.display_name,i.created_at
        from private.chat_topic_invitations i join public.chat_rooms r on r.id=i.room_id and r.kind='topic' and r.owner_id=i.inviter_id
        join private.reader_chat_topic_staff p on p.id=i.inviter_id
        join public.chat_members m on m.room_id=r.id and m.user_id=p.id and m.removed_at is null
        where i.invitee_id=auth.uid() and (select staff from private.topics_actor)"#,
    ),
    Projection::new(
        "topics_inbox",
        r#"select id,room_id,title,display_name,created_at from private.reader_chat_topic_received where status='pending'"#,
    ),
    Projection::new(
        "topics_candidates",
        r#"select p.id,exists(select from private.reader_chat_topic_staff s where s.id=p.id) staff,
        exists(select from public.user_roles u where u.user_id=p.id and u.role='participant') participant
        from public.profiles p where p.active and p.id=any(nullif(current_setting('luminovia.topic_people',true),'')::uuid[])
        and exists(select from private.topics_actor where staff or manager)"#,
    ),
    Projection::new(
        "topics_existing",
        r#"select id,course_run_id from public.chat_rooms where kind='participant_course' and course_run_id=nullif(current_setting('luminovia.topic_run',true),'')::uuid and (select manager from private.topics_actor)"#,
    ),
    Projection::new(
        "topics_courses",
        r#"select j.id,j.course_run_id from public.jobs j
        where current_setting('request.path',true)='/rpc/create_chat_group' and (select manager from private.topics_actor)"#,
    ),
    Projection::new(
        "topics_roster",
        r#"select r.id,e.user_id from public.course_runs r
        join public.course_enrolments e on e.course_run_id=r.id and e.status in ('enrolled','completed')
        join public.profiles p on p.id=e.user_id and p.active
        join public.user_roles u on u.user_id=p.id and u.role='participant'
        join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=r.organisation_id and m.status='active'
        where r.id=nullif(current_setting('luminovia.topic_run',true),'')::uuid and (select manager from private.topics_actor)
        union
        select j.course_run_id,c.lecturer_id from public.jobs j join public.job_claims c on c.job_id=j.id and c.status='confirmed'
        join private.reader_chat_topic_staff p on p.id=c.lecturer_id
        where j.course_run_id=nullif(current_setting('luminovia.topic_run',true),'')::uuid and (select manager from private.topics_actor)"#,
    ),
    Projection::new(
        "topics_grants",
        r#"select r.id,e.user_id from private.reader_chat_topic_managed r
        join public.course_enrolments e on e.course_run_id=r.course_run_id and e.status in ('enrolled','completed')
        where r.kind='participant_course'
        union all
        select r.id,c.lecturer_id from private.reader_chat_topic_managed r join public.jobs j on j.course_run_id=r.course_run_id
        join public.job_claims c on c.job_id=j.id and c.status='confirmed' where r.kind='participant_course'"#,
    ),
];

pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("topics_write_", "exists(select from private.topics_actor) and current_setting('request.path',true) in
        ('/rpc/create_chat_group','/rpc/create_invitation_only_topic','/rpc/invite_topic_member','/rpc/respond_topic_invitation',
        '/rpc/set_topic_invitation_only','/rpc/leave_topic_group','/rpc/transfer_topic_group_owner','/rpc/manage_chat_member')",&[
        ("people","id","public.profiles","id=any(nullif(current_setting('luminovia.topic_people',true),'')::uuid[])","select,update(id)"),
        ("roles","user_id,role","public.user_roles","user_id=any(nullif(current_setting('luminovia.topic_people',true),'')::uuid[])","select,update(user_id)"),
    ])?;
    c.install("topics_write_","current_setting('request.path',true) in ('/rpc/invite_topic_member','/rpc/revoke_topic_invitation',
        '/rpc/set_topic_invitation_only','/rpc/leave_topic_group','/rpc/transfer_topic_group_owner','/rpc/manage_chat_member')",&[
        ("rooms","id,kind,owner_id,invitation_only","public.chat_rooms","id in(select id from private.topics_rooms)","select,update(id)"),
    ])?;
    c.install(
        "topics_write_",
        "current_setting('request.path',true)='/rpc/set_topic_invitation_only'",
        &[(
            "mode",
            "id,invitation_only",
            "public.chat_rooms",
            "id in(select id from private.reader_chat_topic_managed where kind='topic')",
            "select,update(invitation_only)",
        )],
    )?;
    c.install("topics_write_","current_setting('request.path',true)='/rpc/transfer_topic_group_owner'",&[
        ("transfer","id,owner_id","public.chat_rooms","id in(select id from private.topics_rooms where kind='topic') and
            (owner_id=auth.uid() or (owner_id=nullif(current_setting('luminovia.topic_target',true),'')::uuid
             and owner_id in(select user_id from private.messaging_members m where m.room_id=chat_rooms.id and m.active and (m.management or m.general_staff))))",
         "select,update(owner_id)"),
    ])?;
    c.install("topics_write_","current_setting('request.path',true)='/rpc/leave_topic_group'",&[
        ("leave","room_id,user_id,removed_at","public.chat_members",
         "user_id=auth.uid() and room_id in(select id from private.topics_rooms where kind='topic' and owner_id is distinct from auth.uid())",
         "select,update(removed_at)"),
    ])?;
    c.install("topics_write_","current_setting('request.path',true) in ('/rpc/invite_topic_member','/rpc/create_invitation_only_topic')",&[
        ("invite","id,room_id,inviter_id,invitee_id,status,created_at,decided_at","private.chat_topic_invitations",
         "room_id in(select id from private.reader_chat_topic_managed where kind='topic')",
         "select,insert,update(id,inviter_id,status,created_at,decided_at)"),
    ])?;
    c.install(
        "topics_write_",
        "current_setting('request.path',true)='/rpc/revoke_topic_invitation'",
        &[(
            "revoke",
            "id,room_id,status,decided_at",
            "private.chat_topic_invitations",
            "room_id in(select id from private.reader_chat_topic_managed where kind='topic')",
            "select,update(status,decided_at)",
        )],
    )?;
    c.install("topics_write_","current_setting('request.path',true)='/rpc/respond_topic_invitation'",&[
        ("offered","id","public.chat_rooms","id in(select room_id from private.reader_chat_topic_received)","select,update(id)"),
        ("answer","id,room_id,inviter_id,status,decided_at","private.chat_topic_invitations",
         "invitee_id=auth.uid() and id in(select id from private.reader_chat_topic_received)","select,update(status,decided_at)"),
        ("join","room_id,user_id,joined_at,removed_at","public.chat_members",
         "user_id=auth.uid() and room_id in(select room_id from private.reader_chat_topic_received where status in ('pending','accepted'))",
         "select,insert(room_id,user_id),update(joined_at,removed_at)"),
    ])?;
    c.install("topics_write_","current_setting('request.path',true) in ('/rpc/set_topic_invitation_only','/rpc/leave_topic_group',
        '/rpc/transfer_topic_group_owner','/rpc/create_invitation_only_topic','/rpc/create_chat_group','/rpc/manage_chat_member')",&[
        ("log","actor_id,action,resource_id,details","public.audit_events",
         "actor_id=auth.uid() and action in ('chat.group_created','chat.member_added','chat.member_removed','chat.member_left','chat.owner_transferred','chat.invitation_mode_changed')
          and resource_id=nullif(current_setting('luminovia.topic_room',true),'')::uuid","insert"),
    ])?;
    groups(c)
}

fn groups(c: &mut super::commands::Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("topics_write_","current_setting('request.path',true)='/rpc/create_chat_group' and (select manager from private.topics_actor)",&[
        ("runs","id,organisation_id","public.course_runs","archived_at is null and id=nullif(current_setting('luminovia.topic_run',true),'')::uuid","select,update(id)"),
        ("platform","enabled","private.platform_lms_settings","enabled","select,update(enabled)"),
        ("company","id","public.organisations","archived_at is null and id in(select organisation_id from private.topics_write_runs)","select,update(id)"),
        ("premium","organisation_id","private.company_premium_settings","enabled and activation and organisation_id in(select id from private.topics_write_company)","select,update(organisation_id)"),
    ])?;
    c.install("topics_write_","current_setting('request.path',true) in ('/rpc/create_chat_group','/rpc/create_invitation_only_topic')",&[
        ("new","id,kind,title,owner_id,course_run_id,invitation_only","public.chat_rooms",
         "owner_id=auth.uid() and ((kind='topic' and course_run_id is null and (select staff from private.topics_actor))
           or (kind='participant_course' and course_run_id in(select id from private.topics_write_runs)))",
         "select,insert(kind,title,owner_id,course_run_id,invitation_only)"),
        ("initial","room_id,user_id","public.chat_members",
         "room_id=nullif(current_setting('luminovia.topic_room',true),'')::uuid and room_id in(select id from private.topics_write_new)
          and (user_id in(select id from private.topics_candidates where staff or participant) or user_id in(select user_id from private.topics_roster))","insert"),
    ])?;
    c.install("topics_write_","current_setting('request.path',true)='/rpc/manage_chat_member'",&[
        ("members","room_id,user_id,joined_at,removed_at","public.chat_members",
         "room_id in(select id from private.reader_chat_topic_managed where owner_id is distinct from chat_members.user_id)
          and user_id=nullif(current_setting('luminovia.topic_target',true),'')::uuid",
         "select,insert(room_id,user_id),update(joined_at,removed_at)"),
    ])?;
    c.install("topics_write_","current_setting('request.path',true) in ('/rpc/create_chat_group','/rpc/manage_chat_member')",&[
        ("origins","room_id,user_id,manual,assignment,unknown","private.participant_chat_origins",
         "room_id in(select id from private.reader_chat_topic_managed where kind='participant_course')",
         "select,insert,update(manual,assignment,unknown)"),
    ])
}
