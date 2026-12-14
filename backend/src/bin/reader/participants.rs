//! Participant data is restricted to the selected organisation. A verified
//! learner can see only their own pending invitations.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "participant_scope",
        r#"select a.id,i.edition,
        nullif(current_setting('luminovia.participant_org',true),'')::uuid org,
        nullif(current_setting('luminovia.participant_user',true),'')::uuid target,
        exists(select from private.reader_grants where permission='courses.manage') courses,
        exists(select from private.reader_grants where permission='users.manage') users,
        exists(select from private.reader_grants where permission='users.roles.manage') roles,
        exists(select from private.reader_grants where permission='organisations.manage') organisations,
        exists(select from private.reader_grants where permission='finance.gross.read') gross,
        exists(select from private.reader_roles where role='admin') admin,
        exists(select from private.reader_roles where role='management') management
        from private.reader_identity a cross join private.reader_installation i where a.operational"#,
    ),
    Projection::new(
        "participant_manager",
        r#"select a.*,c.organisation_id is not null as client
        from private.participant_scope a left join private.reader_lms_clients c on c.organisation_id=a.org
        where a.courses or c.organisation_id is not null"#,
    ),
    Projection::new(
        "participant_learner",
        r#"select a.id from private.reader_identity a
        join auth.users u on u.id=a.id and u.email_confirmed_at is not null
        where (a.participant or a.operational) and exists(select from public.user_roles where user_id=a.id and role='participant')"#,
    ),
    Projection::new(
        "participant_companies",
        r#"select o.id,o.name,i.edition from public.organisations o
        cross join private.reader_installation i where o.archived_at is null and
        ((i.edition='internal' and i.enabled) or (i.edition<>'internal' and i.licensed_release=i.installed_release
        and i.starts_at<=statement_timestamp() and statement_timestamp()<i.grace_until))
        and (exists(select from private.participant_manager where org=o.id) or
        exists(select from private.company_participant_memberships m join private.participant_learner l on m.user_id=l.id
        where m.organisation_id=o.id and m.status='pending'))"#,
    ),
    Projection::new(
        "participant_access",
        r#"select a.org,c.id is not null as standard,i.enabled platform,a.edition,
        p.enabled,p.activation from private.participant_manager a cross join private.reader_installation i
        left join private.participant_companies c on c.id=a.org
        left join public.organisations o on o.id=a.org and o.archived_at is null
        left join private.company_premium_settings p on p.organisation_id=o.id"#,
    ),
    Projection::new(
        "participant_roster",
        r#"select p.id,p.luminovia_user_id,p.display_name,m.joined_at,m.version,
        m.organisation_id,case when a.edition='internal' then m.company_reference end company_reference,
        c.id class_id,c.name class_name
        from private.participant_manager a join private.participant_companies o on o.id=a.org
        join private.company_participant_memberships m on m.organisation_id=o.id and m.status='active'
        join public.profiles p on p.id=m.user_id and p.active
        left join private.course_classes c on a.edition='internal' and (c.id,c.organisation_id)=(m.class_id,o.id)
        where exists(select from public.user_roles where user_id=p.id and role='participant')"#,
    ),
    Projection::new(
        "participant_internal",
        r#"select a.* from private.participant_manager a
        join private.participant_companies c on c.id=a.org where a.edition='internal'"#,
    ),
    Projection::new(
        "participant_target",
        r#"select a.* from private.participant_internal a
        join private.participant_roster r on r.id=a.target and r.organisation_id=a.org"#,
    ),
    Projection::new(
        "participant_profile",
        r#"select p.display_name,p.locale,p.time_zone
        from private.participant_target a join public.profiles p on p.id=a.target
        where p.id<>a.id and ((a.users and a.roles and (a.admin or (a.management and
        not exists(select from public.user_roles r where r.user_id=p.id and r.role in ('admin','management')))))
        or (a.client and not exists(select from private.company_participant_memberships m where m.user_id=p.id
        and m.organisation_id<>a.org and m.status='active')
        and not exists(select from public.user_roles r where r.user_id=p.id and r.role<>'participant')))"#,
    ),
    Projection::new(
        "participant_employer",
        r#"select a.* from private.participant_scope a
        join public.organisations o on o.id=a.org where a.organisations and a.users and a.roles and (a.gross or a.edition='internal')"#,
    ),
    Projection::new(
        "participant_employee",
        r#"select m.user_id,p.display_name,u.email,p.active,m.created_at,
        exists(select from public.user_roles r where r.user_id=p.id and r.role in ('admin','management')) senior
        from private.participant_employer a join public.client_organisation_memberships m on m.organisation_id=a.org
        join public.profiles p on p.id=m.user_id join auth.users u on u.id=p.id where m.removed_at is null
        and exists(select from public.user_roles r where r.user_id=p.id and r.role='client')"#,
    ),
    Projection::new(
        "participant_mail",
        r#"select c.id,c.name,m.version,r.created_at
        from private.participant_learner l join private.company_participant_memberships m on m.user_id=l.id
        join private.participant_companies c on c.id=m.organisation_id
        join public.invitation_requests r on r.id=m.invitation_id where m.status='pending' and r.status='sent'"#,
    ),
    Projection::new(
        "participant_link",
        r#"select c.id,c.name,m.version,r.created_at,r.expires_at
        from private.participant_learner l join private.company_participant_memberships m on m.user_id=l.id
        join private.participant_companies c on c.id=m.organisation_id
        join private.company_participant_link_requests r on r.id=m.link_request_id and r.target_user_id=l.id
        where m.status='pending' and r.status='pending'"#,
    ),
    // Intentionally omit target identifiers, messages and delivery outcomes.
    Projection::new(
        "participant_dispatches",
        r#"select d.id,d.created_at from private.company_participant_invitation_dispatches d
        join private.participant_internal a on a.org=d.organisation_id"#,
    ),
    Projection::new(
        "participant_requests",
        r#"select r.id,r.created_at from private.company_participant_link_requests r
        join private.participant_internal a on a.org=r.organisation_id"#,
    ),
    Projection::new(
        "participant_receipts",
        r#"select e.id,e.action,e.created_at from public.audit_events e
        join private.participant_internal a on a.org=e.resource_id
        where e.action in ('company.participant_link_accepted','company.participant_reference_changed')"#,
    ),
    Projection::new(
        "participant_events",
        r#"select e.id,e.kind,e.occurred_at from private.company_participant_activity e
        join private.participant_internal a on a.org=e.organisation_id"#,
    ),
    Projection::new(
        "participant_courses",
        r#"select r.id,t.title,r.time_zone,r.published,e.status,
        exists(select from public.jobs j where j.course_run_id=r.id and j.status in ('published','filled')) offered
        from private.participant_target a join public.course_runs r on r.organisation_id=a.org and r.archived_at is null
        join public.course_templates t on t.id=r.template_id
        left join public.course_enrolments e on e.course_run_id=r.id and e.user_id=a.target"#,
    ),
    Projection::new(
        "participant_sessions",
        r#"select s.course_run_id,s.starts_at,s.ends_at,m.register_status,m.state
        from private.participant_courses c join public.course_sessions s on s.course_run_id=c.id
        left join private.course_attendance m on m.session_id=s.id and m.user_id=(select target from private.participant_target)"#,
    ),
    // Route and actor are fixed by transaction setup. In particular a learner
    // accepting a link cannot substitute a different participant identifier.
    Projection::new(
        "participant_writer",
        r#"select a.id,a.org,a.target,a.edition from private.participant_manager a
        where current_setting('request.path',true) in ('/rpc/set_account_roles_checked','/rpc/request_company_participant_link',
        '/rpc/remove_company_participant','/rpc/set_company_participant_class',
        '/rpc/assign_company_participant_courses','/rpc/save_company_participant_profile')
        union all select l.id,nullif(current_setting('luminovia.participant_org',true),'')::uuid,l.id,i.edition
        from private.participant_learner l cross join private.reader_installation i
        where current_setting('request.path',true)='/rpc/accept_company_participant_invitation'"#,
    ),
    Projection::new(
        "participant_writable",
        r#"select a.* from private.participant_writer a
        join public.organisations o on o.id=a.org and o.archived_at is null cross join private.reader_installation i
        where (i.edition='internal' and i.enabled) or (i.edition<>'internal' and i.licensed_release=i.installed_release
        and i.starts_at<=statement_timestamp() and statement_timestamp()<i.expires_at)"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("participant_edit_","current_setting('request.path',true)='/rpc/set_company_participant_reference' and exists(select from private.participant_target)",&[
        ("platform","enabled","private.platform_lms_settings","enabled","select,update(enabled)"),
        ("company","id","public.organisations","id=(select org from private.participant_target) and archived_at is null","select,update(id)"),
        ("membership","organisation_id,user_id,version,company_reference,company_reference_written_by,company_reference_written_version","private.company_participant_memberships","(organisation_id,user_id)=(select org,target from private.participant_target) and status='active'","select,update(version,company_reference,company_reference_written_by,company_reference_written_version)"),
        ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='company.participant_reference_changed' and resource_id=(select org from private.participant_target)","insert")
    ])?;
    c.install("participant_lock_","exists(select from private.participant_writable)",&[
        ("platform","enabled","private.platform_lms_settings","enabled and (select edition='internal' from private.participant_writable)","select,update(enabled)"),
        ("installation","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
        ("company","id","public.organisations","id=(select org from private.participant_writable) and archived_at is null","select,update(id)"),
        ("people","id","public.profiles","id in(auth.uid(),(select target from private.participant_writable)) and exists(select from private.participant_roster where id=(select target from private.participant_writable))","select,update(id)"),
        ("roles","user_id,role","public.user_roles","user_id in(auth.uid(),(select target from private.participant_writable)) and current_setting('request.path',true)='/rpc/set_company_participant_class' and exists(select from private.participant_roster where id=(select target from private.participant_writable))","select,update(user_id)"),
        ("client","organisation_id","public.client_organisation_memberships","organisation_id=(select org from private.participant_writable) and user_id=auth.uid() and removed_at is null","select,update(organisation_id)")
    ])?;
    c.install("participant_change_","current_setting('request.path',true) in ('/rpc/remove_company_participant','/rpc/accept_company_participant_invitation') and exists(select from private.participant_writer)",&[
        ("receipt","actor_id,request_id,organisation_id,user_id,command,result","private.company_participant_membership_commands","actor_id=auth.uid() and request_id=current_setting('luminovia.participant_request',true)::uuid","select,insert"),
        ("membership","organisation_id,user_id,version,status,joined_at,removed_at,invitation_id,link_request_id","private.company_participant_memberships","(organisation_id,user_id)=(select org,target from private.participant_writable) and exists(select from public.user_roles r where r.user_id=(select target from private.participant_writable) and r.role='participant')","select,update(version,status,joined_at,removed_at)"),
        ("email","id,created_at","public.invitation_requests","current_setting('request.path',true)='/rpc/accept_company_participant_invitation' and organisation_id=(select org from private.participant_writable) and requested_role='participant' and status='sent' and id in(select invitation_id from private.participant_change_membership)","select"),
        ("link","id,status,expires_at","private.company_participant_link_requests","current_setting('request.path',true)='/rpc/accept_company_participant_invitation' and target_user_id=auth.uid() and id in(select link_request_id from private.participant_change_membership)","select,update(status)"),
        ("enrolments","course_run_id,user_id,status,updated_at","public.course_enrolments","current_setting('request.path',true)='/rpc/remove_company_participant' and user_id=(select target from private.participant_writable) and course_run_id in(select id from public.course_runs where organisation_id=(select org from private.participant_writable))","select,update(status,updated_at)"),
        ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in('company.participant_link_accepted','company.participant_membership_removed') and resource_id=(select org from private.participant_writable)","insert")
    ])?;
    c.install("participant_invite_","current_setting('request.path',true)='/rpc/request_company_participant_link' and exists(select from private.participant_writable)",&[
        ("prior","request_id,organisation_id,luminovia_user_id,created_at","private.company_participant_link_requests","requested_by=auth.uid()","select"),
        ("candidate","id","public.profiles","id<>auth.uid() and active and luminovia_user_id=current_setting('luminovia.participant_code',true) and id in(select user_id from public.user_roles where role='participant')","select"),
        ("link","id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at","private.company_participant_link_requests","requested_by=auth.uid() and organisation_id=(select org from private.participant_writable) and (target_user_id is null or target_user_id in(select id from private.participant_invite_candidate))","select(id),insert"),
        ("membership","organisation_id,user_id,version,status,joined_at,removed_at,invited_by,invitation_id,link_request_id","private.company_participant_memberships","organisation_id=(select org from private.participant_writable) and user_id in(select id from private.participant_invite_candidate)","select,insert,update(version,status,joined_at,removed_at,invited_by,invitation_id,link_request_id)")
    ])?;
    c.install("participant_class_","current_setting('request.path',true)='/rpc/set_company_participant_class' and exists(select from private.participant_roster where id=(select target from private.participant_writable))",&[
        ("membership","version,class_id","private.company_participant_memberships","(organisation_id,user_id)=(select org,target from private.participant_writable) and status='active'","select,update(version,class_id)"),
        ("options","id","private.course_classes","organisation_id=(select org from private.participant_writable)","select,update(id)"),
        ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='company.participant_class_changed' and resource_id=(select org from private.participant_writable)","insert")
    ])?;
    c.install("participant_profile_","current_setting('request.path',true)='/rpc/save_company_participant_profile' and exists(select from private.participant_profile)",&[
        ("write","id,display_name,locale,time_zone","public.profiles","id=(select target from private.participant_target)","select,update(display_name,locale,time_zone)"),
        ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='account.profile_updated' and resource_id=(select target from private.participant_target)","insert")
    ])?;
    c.install("participant_assign_","current_setting('request.path',true)='/rpc/assign_company_participant_courses' and exists(select from private.participant_target)",&[
        ("runs","id","public.course_runs","organisation_id=(select org from private.participant_target) and archived_at is null and id=any(current_setting('luminovia.participant_runs',true)::uuid[])","select,update(id)"),
        ("membership","user_id","private.company_participant_memberships","(organisation_id,user_id)=(select org,target from private.participant_target) and status='active'","select,update(user_id)"),
        ("enrolments","course_run_id,user_id,status,enrolled_by,updated_at,course_content_version,course_completion_policy_version","public.course_enrolments","course_run_id in(select id from private.participant_assign_runs) and user_id=(select target from private.participant_target)","select,insert,update(status,updated_at,course_content_version)"),
        ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.enrolment.changed' and resource_id in(select id from private.participant_assign_runs)","insert"),
        ("rooms","id,course_run_id","public.chat_rooms","kind='participant_course' and course_run_id in(select id from private.participant_assign_runs)","select,update(id)"),
        ("origins","room_id,user_id,assignment,manual,unknown","private.participant_chat_origins","room_id in(select id from private.participant_assign_rooms) and user_id=(select target from private.participant_target)","select,insert,update(assignment,manual,unknown)"),
        ("members","room_id,user_id,removed_at,joined_at","public.chat_members","room_id in(select id from private.participant_assign_rooms) and user_id=(select target from private.participant_target)","select,insert,update(removed_at,joined_at)")
    ])
}
