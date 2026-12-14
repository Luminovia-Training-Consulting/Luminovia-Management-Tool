//! Bind every transient grant to a live Supabase session. Restrict lookups
//! to the hashed proof triplet and never project signing or verification keys.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "launch_match",
        r#"select h.registration_id,h.registration_version,h.resource_link_id,h.portal_origin
 from private.lti_launch_hints h join private.placement_session s on s.id=h.session_id
 where h.actor=auth.uid() and h.expires_at>clock_timestamp() and current_setting('request.path',true)='/rpc/consume_lti_launch'
 and h.hint_hash=decode(nullif(current_setting('luminovia.launch_hint',true),''),'hex')
 and h.message_hash=decode(nullif(current_setting('luminovia.launch_message',true),''),'hex')
 and h.browser_hash=decode(nullif(current_setting('luminovia.launch_browser',true),''),'hex')"#,
    ),
    Projection::new(
        "launch_scope",
        r#"select c.id,c.organisation_id,c.edition,c.manager,c.teacher,c.learner,c.premium,s.id as session_id,
 k.path,r.id as registration,r.version,h.resource_link_id,h.portal_origin
 from private.learning_file_context c cross join private.placement_session s
 cross join (select current_setting('request.path',true) as path) k
 left join private.launch_match h on k.path='/rpc/consume_lti_launch'
 left join private.lti_course_registrations r on r.run_id=c.id and r.active and
 ((k.path='/rpc/consume_lti_launch' and r.id=h.registration_id and r.version=h.registration_version)
 or (k.path in ('/rpc/prepare_lti_launch','/rpc/prepare_lti_placement')
 and r.id=nullif(current_setting('luminovia.launch_registration',true),'')::uuid))
 where c.writable and ((k.path='/rpc/lti_begin_dynamic_registration'
 and c.manager and c.premium and c.id=nullif(current_setting('luminovia.launch_run',true),'')::uuid)
 or (r.id is not null and (c.manager or c.teacher or c.learner)
 and (c.premium or (not r.ags_enabled and not r.nrps_enabled and r.deep_link_uri is null and r.tool_public_key is null
 and not exists(select from private.lti_ags_lineitems m where m.registration_id=r.id)
 and not exists(select from private.lti_resource_links l where l.registration_id=r.id)))))"#,
    ),
    Projection::new(
        "launch_registration",
        r#"select r.id,r.version,r.client_id,r.login_uri,r.target_uri,r.redirect_uri,r.context_id,
 r.deep_link_uri,r.tool_public_key is not null as pinned,r.ags_enabled,r.nrps_enabled,r.registration_scopes,
 c.premium,c.manager,c.teacher,c.learner,c.portal_origin,c.resource_link_id
 from private.launch_scope c join private.lti_course_registrations r on r.id=c.registration and r.version=c.version and r.active"#,
    ),
    Projection::new(
        "launch_columns",
        r#"select m.id from private.launch_scope c join private.lti_ags_lineitems m on m.registration_id=c.registration
 where c.path='/rpc/consume_lti_launch' and c.premium and m.archived_at is null and m.resource_link_id=coalesce(c.resource_link_id,c.registration)"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("launch_lock_","exists(select from private.launch_scope)",&[
 ("identity","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("run","id","public.course_runs","id=(select id from private.launch_scope) and archived_at is null","select,update(id)"),
 ("platform","singleton","private.platform_lms_settings","singleton and enabled","select,update(singleton)"),
 ("company","id","public.organisations","id=(select organisation_id from private.launch_scope) and archived_at is null","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id=(select organisation_id from private.launch_scope) and enabled and activation","select,update(organisation_id)"),
 ("account","id","auth.users","id=auth.uid()","select,update(id)"),
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role,user_id","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("client","organisation_id,user_id","public.client_organisation_memberships","user_id=auth.uid() and removed_at is null and organisation_id=(select organisation_id from private.launch_scope)","select,update(organisation_id)"),
 ("tool","id","private.lti_course_registrations","active and id=(select registration from private.launch_scope)","select,update(id)"),
 ("link","id,registration_id,target_uri,custom","private.lti_resource_links",
 "active and registration_id=(select registration from private.launch_scope where premium)
 and id=(select case when path='/rpc/consume_lti_launch' then resource_link_id else nullif(current_setting('luminovia.launch_link',true),'')::uuid end from private.launch_scope)","select,update(id)")
 ])?;
    c.install("launch_begin_","exists(select from private.launch_scope where path='/rpc/lti_begin_dynamic_registration' and premium and manager)",&[
 ("remove","run_id","private.lti_registration_grants","run_id=(select id from private.launch_scope) and (actor=auth.uid() or expires_at<=clock_timestamp())","select,delete"),
 ("grant","token_hash,run_id,actor,session_id,provider_origin,jwks_uri,verification_key,allow_roster,allow_grades,expires_at","private.lti_registration_grants",
 "run_id=(select id from private.launch_scope) and actor=auth.uid() and session_id=(select session_id from private.launch_scope)
 and expires_at<=clock_timestamp()+interval '15 minutes'","insert")
 ])?;
    c.install("launch_prepare_","exists(select from private.launch_scope where path in ('/rpc/prepare_lti_placement','/rpc/prepare_lti_launch'))",&[
 ("remove","registration_id","private.lti_launch_hints","registration_id=(select registration from private.launch_scope) and (actor=auth.uid() or expires_at<=clock_timestamp())","select,delete"),
 ("hint","hint_hash,message_hash,browser_hash,registration_id,registration_version,actor,session_id,expires_at,resource_link_id,portal_origin","private.lti_launch_hints",
 "actor=auth.uid() and (registration_id,registration_version,session_id) in(select registration,version,session_id from private.launch_scope)
 and expires_at<=clock_timestamp()+interval '5 minutes'
 and ((portal_origin is null and (select teacher or learner from private.launch_scope))
 or (portal_origin is not null and resource_link_id is null and (select premium and (manager or teacher) and pinned and deep_link_uri is not null from private.launch_registration)))
 and (resource_link_id is null or resource_link_id in(select id from private.launch_lock_link))","insert")
 ])?;
    c.install("launch_consume_","exists(select from private.launch_scope where path='/rpc/consume_lti_launch')",&[
 ("hint","registration_id","private.lti_launch_hints",
 "actor=auth.uid() and session_id=(select id from private.placement_session) and expires_at>clock_timestamp()
 and hint_hash=decode(nullif(current_setting('luminovia.launch_hint',true),''),'hex')
 and message_hash=decode(nullif(current_setting('luminovia.launch_message',true),''),'hex')
 and browser_hash=decode(nullif(current_setting('luminovia.launch_browser',true),''),'hex')","select,delete"),
 ("expire","registration_id","private.lti_launch_replay","registration_id=(select registration from private.launch_scope) and expires_at<=clock_timestamp()","select,delete"),
 ("replay","registration_id,nonce_hash,state_hash,expires_at","private.lti_launch_replay","registration_id=(select registration from private.launch_scope) and expires_at<=clock_timestamp()+interval '30 minutes'","insert"),
 ("purge","registration_id","private.lti_deep_link_selections","registration_id=(select registration from private.launch_scope where portal_origin is not null and premium and (manager or teacher)) and expires_at<=clock_timestamp()","select,delete"),
 ("selection","data_hash,registration_id,registration_version,actor,session_id,portal_origin,expires_at","private.lti_deep_link_selections",
 "actor=auth.uid() and (registration_id,registration_version,session_id,portal_origin) in
 (select registration,version,session_id,portal_origin from private.launch_scope where premium and (manager or teacher))
 and expires_at<=clock_timestamp()+interval '15 minutes'","insert"),
 ("subject","registration_id,user_id,subject_id","private.lti_subjects",
 "registration_id=(select registration from private.launch_scope) and user_id=auth.uid()","select,insert(registration_id,user_id)")
 ])
}
