//! Course-scoped placements. No launch credentials or signing keys.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

// Separate operator action. The API's normal reader, writer and chat pool
// receive no grants here. Never seed, rotate or print an export identity.
pub(super) fn key(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"begin;
 set local search_path=pg_catalog;
 set local lock_timeout='5s';
 select (case when exists(select from pg_roles r where r.rolname='{login}' and r.rolcanlogin
 and not(r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls or r.rolinherit)
 and not exists(select from pg_auth_members m where r.oid in(m.member,m.roleid))
 and not has_any_column_privilege(r.oid,'private.xapi_export_identity','SELECT')
 and not exists(select from pg_class c join pg_namespace n on c.relnamespace=n.oid
 where ((n.nspname='vault' and c.relname='decrypted_secrets') or (n.nspname='private' and c.relname='chat_backend_keys'))
 and has_any_column_privilege(r.oid,c.oid,'SELECT')))
 and exists(select from private.xapi_export_identity where singleton and pseudonym_key is not null)
 then '{login}' else '' end)::regrole;
 drop view if exists private.xapi_backend_identity;
 create view private.xapi_backend_identity with (security_barrier=true) as
 select pseudonym_key from private.xapi_export_identity
 where singleton and current_user=session_user and session_user='{login}'::name;
 revoke all on private.xapi_backend_identity from public,anon,authenticated,service_role;
 grant usage on schema private to "{login}";
 grant select on private.xapi_backend_identity to "{login}";
 commit;"#
    )
}

pub(super) fn session(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r"select to_regclass('auth.sessions') is not null as native_sessions \gset
\if :native_sessions"
    )?;
    SESSION.emit(out, login)?;
    writeln!(out, r"\else")?;
    SESSION.emit_rows(out, login, "select null::uuid id where false")?;
    writeln!(out, r"\endif")
}
const SESSION: Projection = Projection::new(
    "placement_session",
    r#"select id from auth.sessions
 where user_id=auth.uid() and id=nullif(auth.jwt()->>'session_id','')::uuid
 and current_setting('request.path',true) in ('/rpc/lti_deep_link_review','/rpc/prepare_lti_launch','/rpc/prepare_lti_placement','/rpc/consume_lti_launch','/rpc/lti_begin_dynamic_registration')
 and (not_after is null or not_after>clock_timestamp())"#,
);

pub(super) const PROJECTIONS: &[Projection] = &[
    SESSION,
    Projection::new(
        "lti_placement_scope",
        r#"select c.id,c.organisation_id,c.manager,c.teacher,c.learner,c.writable,c.premium,k.route,k.key,k.intent
 from (select current_setting('request.path',true) route,nullif(current_setting('luminovia.placement_key',true),'')::uuid key,
 current_setting('luminovia.placement_intent',true) intent) k
 join private.learning_file_context c on (k.route in ('/rpc/course_lti_tools','/rpc/save_course_lti_tool','/rpc/course_xapi_statements','/rpc/course_xapi_delivery_monitor')
 and c.id=nullif(current_setting('luminovia.placement_run',true),'')::uuid)
 or (k.route in ('/rpc/course_lti_ags_grades','/rpc/configure_course_lti_ags','/rpc/configure_course_lti_advantage',
 '/rpc/configure_course_lti_deep_link','/rpc/lti_deep_link_review') and exists(
 select from private.lti_course_registrations r where r.run_id=c.id and
 ((k.route<>'/rpc/lti_deep_link_review' and r.id=k.key) or (k.route='/rpc/lti_deep_link_review' and
 ((k.intent='withdraw' and exists(select from private.lti_resource_links l where l.id=k.key and l.registration_id=r.id))
 or (k.intent in ('read','publish') and exists(select from private.lti_deep_link_selections s join private.placement_session a on a.id=s.session_id
 where s.id=k.key and s.registration_id=r.id and s.actor=auth.uid() and s.responded and s.expires_at>clock_timestamp())))))))
 where (k.route='/rpc/course_lti_tools' and (c.manager or c.teacher or c.learner))
 or (k.route='/rpc/save_course_lti_tool' and c.manager and c.writable
 and not exists(select from private.lti_course_registrations r where r.id=k.key and r.run_id<>c.id))
 or (c.premium and ((k.route='/rpc/course_lti_ags_grades' and (c.manager or c.teacher))
 or (k.route='/rpc/lti_deep_link_review' and (c.manager or c.teacher) and c.writable)
 or (c.manager and k.route in ('/rpc/course_xapi_statements','/rpc/course_xapi_delivery_monitor'))
 or (c.manager and c.writable and k.route in ('/rpc/configure_course_lti_ags','/rpc/configure_course_lti_advantage','/rpc/configure_course_lti_deep_link'))))"#,
    ),
    Projection::new(
        "placement_registration_facts",
        "select r.id from private.lti_course_registrations r join private.lti_placement_scope c on c.id=r.run_id where c.route='/rpc/save_course_lti_tool'",
    ),
    Projection::new(
        "placement_visible",
        r#"select r.id,r.title,r.active,r.version,r.target_uri,r.ags_enabled,
 r.tool_public_key is not null pinned,r.deep_link_uri is not null picker,
 exists(select from private.lti_ags_lineitems m where m.registration_id=r.id and m.archived_at is null) has_columns,
 case when c.manager then r.client_id end client_id,case when c.manager then r.login_uri end login_uri,
 case when c.manager then r.redirect_uri end redirect_uri,case when c.manager then r.nrps_enabled end nrps_enabled,
 case when c.manager then r.tool_public_key end tool_public_key,case when c.manager then r.deep_link_uri end deep_link_uri
 from private.lti_placement_scope c join private.lti_course_registrations r on r.run_id=c.id
 where c.route in ('/rpc/course_lti_tools','/rpc/save_course_lti_tool') and (r.active or c.manager)
 and (c.premium or (not r.nrps_enabled and not r.ags_enabled and r.deep_link_uri is null and r.tool_public_key is null
 and not exists(select from private.lti_ags_lineitems m where m.registration_id=r.id)
 and not exists(select from private.lti_resource_links l where l.registration_id=r.id)))"#,
    ),
    Projection::new(
        "placement_links",
        r#"select l.id,l.title,l.target_uri,l.registration_id from private.lti_resource_links l
 join private.placement_visible r on r.id=l.registration_id where l.active"#,
    ),
    Projection::new(
        "placement_roster",
        r#"select distinct c.id run_id,c.organisation_id,e.user_id,p.display_name,c.route,c.key
 from private.lti_placement_scope c join public.course_enrolments e on e.course_run_id=c.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id and p.active
 join public.user_roles u on u.user_id=p.id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=c.organisation_id and m.status='active'
 where c.route in ('/rpc/course_lti_ags_grades','/rpc/course_xapi_statements')"#,
    ),
    Projection::new(
        "placement_columns",
        r#"select m.id,m.label,m.score_maximum as maximum from private.lti_placement_scope c
 join private.lti_ags_lineitems m on m.registration_id=c.key and m.archived_at is null where c.route='/rpc/course_lti_ags_grades'"#,
    ),
    Projection::new(
        "placement_scores",
        r#"select g.line_item_id,s.subject_id,p.display_name name,g.score_ratio,m.score_maximum,g.grading_progress,g.comment
 from private.placement_roster p join private.lti_subjects s on s.registration_id=p.key and s.user_id=p.user_id
 join private.lti_ags_results g using(registration_id,subject_id) join private.lti_ags_lineitems m on m.registration_id=p.key and m.id=g.line_item_id
 where p.route='/rpc/course_lti_ags_grades' and m.archived_at is null"#,
    ),
    Projection::new(
        "placement_stage",
        r#"select c.id run_id,s.id,s.registration_id,s.selection,r.ags_enabled
 from private.lti_placement_scope c join private.lti_deep_link_selections s on s.id=c.key and s.actor=auth.uid() and s.responded
 join private.placement_session a on a.id=s.session_id join private.lti_course_registrations r on r.id=s.registration_id
 and r.run_id=c.id and r.version=s.registration_version and r.active and r.deep_link_uri is not null and r.tool_public_key is not null
 where c.route='/rpc/lti_deep_link_review' and c.intent in ('read','publish') and s.expires_at>clock_timestamp()"#,
    ),
    Projection::new(
        "placement_delivery",
        r#"select s.through,s.reported_at,s.submitted,s.retries,s.failure
 from private.lti_placement_scope c join private.course_xapi_delivery_status s on s.run_id=c.id where c.route='/rpc/course_xapi_delivery_monitor'"#,
    ),
    EXPORT,
];
pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install("placement_", "exists(select from private.lti_placement_scope c where c.writable and c.route in ('/rpc/save_course_lti_tool','/rpc/lti_deep_link_review','/rpc/configure_course_lti_advantage','/rpc/configure_course_lti_ags','/rpc/configure_course_lti_deep_link'))",&[
 ("lock_course","id","public.course_runs","id=(select id from private.lti_placement_scope) and archived_at is null","select,update(id)"),
 ("lock_actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("lock_roles","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id=(select id from private.lti_placement_scope) and action in ('course.lti_registration_saved','course.lti_advantage_configured','course.lti_ags_configured','course.lti_deep_link_configured','course.lti_resource_published','course.lti_resource_withdrawn')","insert"),
 ])?;
    c.install("placement_","exists(select from private.lti_placement_scope where route='/rpc/save_course_lti_tool')",&[
 ("save","id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active,version","private.lti_course_registrations","run_id=(select id from private.lti_placement_scope) and id=(select key from private.lti_placement_scope)","select,insert(id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active),update(title,login_uri,redirect_uri,target_uri,active,version)"),
 ])?;
    c.install("placement_","exists(select from private.lti_placement_scope where route in ('/rpc/configure_course_lti_advantage','/rpc/configure_course_lti_ags','/rpc/configure_course_lti_deep_link'))",&[
 ("configure","id,run_id,tool_public_key,ags_enabled,nrps_enabled,deep_link_uri,version","private.lti_course_registrations","id=(select key from private.lti_placement_scope) and run_id=(select id from private.lti_placement_scope)","select,update(tool_public_key,ags_enabled,nrps_enabled,deep_link_uri,version)"),
 ])?;
    c.install("placement_","exists(select from private.lti_placement_scope where route='/rpc/lti_deep_link_review')",&[
 ("pin","id","private.lti_course_registrations","id=(select registration_id from private.placement_stage)","select,update(id)"),
 ("withdraw","id,active","private.lti_resource_links","id=(select key from private.lti_placement_scope where intent='withdraw')","select,update(active)"),
 ("resource","id,registration_id,title,target_uri,custom,active","private.lti_resource_links","id=(select id from private.placement_stage) and registration_id=(select registration_id from private.placement_stage)","select"),
 ("publish","id,registration_id,title,target_uri,custom","private.lti_resource_links","id=(select id from private.placement_stage) and registration_id=(select registration_id from private.placement_stage) and (select intent='publish' from private.lti_placement_scope)","insert"),
 ("line","registration_id,id,resource_link_id,label,score_maximum,resource_id,tag","private.lti_ags_lineitems","registration_id=(select registration_id from private.placement_stage where ags_enabled) and id=resource_link_id and id=(select key from private.lti_placement_scope where intent='publish')","insert")
 ])
}

// Only the native reader can fetch these rows. Expose no question text,
// answer labels, scoring notes or pseudonym secrets to this connection.
const EXPORT: Projection = Projection::new(
    "placement_statement_facts",
    r#"
with roster as materialized (
 select run_id,organisation_id,user_id,
 nullif(current_setting('luminovia.xapi_start',true),'')::timestamptz lo,
 nullif(current_setting('luminovia.xapi_end',true),'')::timestamptz hi
 from private.placement_roster where route='/rpc/course_xapi_statements'
 and current_query() collate "C"=$facts$select happened::text,kind,version::text,data::text,source_id::text,user_id::text,organisation_id::text,part,score,passed,option_count,correct::text,maximums::text,threshold from private.placement_statement_facts limit 2001$facts$
), attempts as materialized (
 select a.id,a.user_id,a.run_id,a.created_at,a.quiz_version,a.request_id,a.score,a.passed,a.answers
 from roster r join private.course_quiz_attempts a using(run_id,user_id)
 where a.created_at>=r.lo and a.created_at<r.hi limit 2001
), facts(id,user_id,happened,kind,part,version,data,score,passed,option_count,correct,maximums,threshold) as (
 select id,user_id,created_at,'attempt'::text,''::text,quiz_version,null::jsonb,score::text,passed::text,null::integer,null::jsonb,null::jsonb,null::integer
 from attempts
 union all
 select a.id,a.user_id,a.created_at,'h5p-answer',s.position::text,a.quiz_version,
 answer.value,null,null,jsonb_array_length(q.questions->s.position->'options'),q.questions->s.position->'correct',null,null
 from attempts a join private.course_quiz_versions q on (q.run_id,q.version)=(a.run_id,a.quiz_version)
 left join private.course_quiz_pool_draws d on (d.run_id,d.quiz_version,d.user_id,d.request_id)=(a.run_id,a.quiz_version,a.user_id,a.request_id)
 cross join lateral jsonb_array_elements(a.answers) with ordinality answer(value,idx)
 join private.course_quiz_bank_sources s on (s.run_id,s.quiz_version,s.position)=(a.run_id,a.quiz_version,
 case when d.request_id is null then answer.idx::integer-1 else d.positions[answer.idx::integer] end)
 join private.lms_h5p_question_imports h on h.question_id=s.question_id
 where jsonb_typeof(answer.value)='number'
 union all
 select c.id,c.user_id,c.created_at,'completion','',null,null,null,null,null,null,null,null
 from roster r join private.course_completion_records c using(run_id,user_id) where c.created_at>=r.lo and c.created_at<r.hi
 union all
 select c.id,c.user_id,c.revoked_at,'revocation','',null,null,null,null,null,null,null,null
 from roster r join private.course_completion_records c using(run_id,user_id) where c.revoked_at>=r.lo and c.revoked_at<r.hi
 union all
 select g.run_id,g.user_id,g.released_at,'weighted-grade',g.revision::text,null,
 null,v.snapshot->>'percent',v.snapshot->>'passed',null,null,null,null
 from roster r join private.course_weighted_releases g using(run_id,user_id)
 join private.course_weighted_reviews v on (v.run_id,v.user_id,v.revision)=(g.run_id,g.user_id,g.review_revision)
 where g.released_at>=r.lo and g.released_at<r.hi
 union all
 select v.run_id,v.learner_id,v.released_at,'text-exam',v.revision::text,v.exam_revision,
 v.points,null,null,null,null,jsonb_path_query_array(e.questions,'$[*].max_points'),e.pass_percent
 from roster r join private.course_text_exam_reviews v on (v.run_id,v.learner_id)=(r.run_id,r.user_id)
 join private.course_text_exam_versions e on (e.run_id,e.revision)=(v.run_id,v.exam_revision)
 where v.released_at>=r.lo and v.released_at<r.hi
 union all
 select p.version_id,p.user_id,p.completed_at,'h5p-playback','',null,null,null,null,null,null,null,null
 from roster r join private.course_h5p_packages h on h.run_id=r.run_id and not h.practice and h.published_at is not null
 join private.course_h5p_progress p on p.version_id=h.version_id and p.user_id=r.user_id
 where p.completed_at>=r.lo and p.completed_at<r.hi
 union all
 select p.version_id,p.user_id,p.completed_at,'scorm-playback',p.item_id::text,null,null,null,null,null,null,null,null
 from roster r join private.course_scorm_packages h on h.run_id=r.run_id and h.published_at is not null
 join private.course_scorm_progress p on p.version_id=h.version_id and p.user_id=r.user_id and p.reportable
 where p.completed_at>=r.lo and p.completed_at<r.hi
)
 select b.happened,b.kind,b.version,b.data,b.id source_id,b.user_id,r.organisation_id,b.part,
 b.score,b.passed,b.option_count,b.correct,b.maximums,b.threshold
 from facts b join roster r using(user_id)"#,
);
