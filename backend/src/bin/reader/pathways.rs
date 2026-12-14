//! Only authorised programme rows are projected. Reports and transitions live in Rust.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "paths_actor",
        r#"select a.id,p.display_name,i.edition,
 exists(select from private.reader_grants where permission='courses.manage') as staff,
 (i.edition='internal' or statement_timestamp()<i.expires_at) as writable,
 nullif(current_setting('luminovia.path_program',true),'')::uuid as program,
 nullif(current_setting('luminovia.path_org',true),'')::uuid as org,
 nullif(current_setting('luminovia.path_person',true),'')::uuid as person
 from private.reader_identity a join public.profiles p on p.id=a.id cross join private.reader_installation i
 where (a.operational or a.participant) and (i.edition='internal' or
 (i.licensed_release=i.installed_release and i.starts_at<=statement_timestamp() and statement_timestamp()<i.grace_until))"#,
    ),
    Projection::new(
        "paths_orgs",
        r#"select o.id,o.name,
 a.staff or exists(select from private.reader_lms_clients x where x.organisation_id=o.id) as manager,
 ((i.edition='internal' and exists(select from private.company_premium_settings s where s.organisation_id=o.id and s.enabled and s.activation)) or (i.edition<>'internal' and not exists(select from private.installation_verified_licence l join private.academy_course_access x using(installation_id) where x.release_commit=l.terms->>'release_commit' and l.terms->'modules'='["lms-standard"]'::jsonb))) as grades
 from public.organisations o cross join private.paths_actor a cross join private.reader_installation i
 where o.archived_at is null and (i.edition<>'internal' or i.enabled)
 and (a.staff or exists(select from private.reader_lms_clients x where x.organisation_id=o.id)
 or exists(select from private.company_participant_memberships m join public.user_roles u on u.user_id=m.user_id
 where m.user_id=a.id and m.status='active' and u.role='participant' and m.organisation_id=o.id))"#,
    ),
    Projection::new(
        "paths_programs",
        r#"select p.id,p.organisation_id,p.title,p.description,p.sequential,p.archived_at,p.version,p.path_rules,
 o.name,o.manager,o.grades,exists(select from private.learning_program_members m where m.program_id=p.id and m.user_id=a.id
 and exists(select from private.company_participant_memberships x join public.user_roles u on u.user_id=x.user_id
 where x.organisation_id=o.id and x.status='active' and x.user_id=a.id and u.role='participant')) as learner
 from private.learning_programs p join private.paths_orgs o on o.id=p.organisation_id cross join private.paths_actor a
 where o.manager or exists(select from private.learning_program_members m where m.program_id=p.id and m.user_id=a.id)"#,
    ),
    Projection::new(
        "paths_selected",
        "select p.* from private.paths_programs p join private.paths_actor a on p.id=a.program",
    ),
    Projection::new(
        "paths_classes",
        "select id,name from private.course_classes where organisation_id in(select organisation_id from private.paths_selected where manager)",
    ),
    Projection::new(
        "paths_members",
        r#"select m.user_id,p.display_name,x.class_id,x.version,x.status,
 (p.active and x.status='active' and exists(select from public.user_roles r where r.user_id=p.id and r.role='participant')) is true as active
 from private.learning_program_members m join private.paths_selected s on s.id=m.program_id
 join public.profiles p on p.id=m.user_id left join private.company_participant_memberships x
 on x.user_id=m.user_id and x.organisation_id=s.organisation_id where s.manager or m.user_id=auth.uid()"#,
    ),
    Projection::new(
        "paths_candidates",
        r#"select p.id,p.display_name,p.luminovia_user_id from public.profiles p
 join private.company_participant_memberships m on m.user_id=p.id join private.paths_selected s on s.organisation_id=m.organisation_id
 where s.manager and s.archived_at is null and p.active and m.status='active' and (select writable from private.paths_actor)
 and exists(select from public.user_roles r where r.user_id=p.id and r.role='participant')
 and not exists(select from private.learning_program_members x where x.program_id=s.id and x.user_id=p.id)"#,
    ),
    Projection::new(
        "paths_runs",
        r#"select r.id,t.title,r.organisation_id,f.starts_at from public.course_runs r
 join public.course_templates t on t.id=r.template_id left join lateral
 (select starts_at from public.course_sessions where course_run_id=r.id order by starts_at limit 1) f on true
 where r.published and r.archived_at is null and r.organisation_id in(select id from private.paths_orgs where manager)
 and (select writable from private.paths_actor)"#,
    ),
    Projection::new(
        "paths_steps",
        r#"select c.position,c.title,c.course_id,c.curriculum_course_id,r.id run,r.published,r.archived_at
 from private.learning_program_courses c join private.paths_selected s on s.id=c.program_id
 left join public.course_runs r on r.id=c.course_id and r.organisation_id=s.organisation_id"#,
    ),
    Projection::new(
        "paths_curricula",
        "select revision,curriculum from private.learning_program_curriculum_revisions where program_id in(select id from private.paths_selected)",
    ),
    Projection::new(
        "paths_exceptions",
        r#"select e.position,e.user_id,e.revision,e.active from private.learning_program_path_exceptions e
 join private.paths_members m on m.user_id=e.user_id where e.program_id=(select program from private.paths_actor)"#,
    ),
    Projection::new(
        "paths_enrolments",
        r#"select course_run_id,user_id,status,updated_at from public.course_enrolments
 where course_run_id in(select run from private.paths_steps) and user_id in(select user_id from private.paths_members)"#,
    ),
    Projection::new(
        "paths_receipts",
        r#"select id,run_id,user_id,created_at,revoked_at from private.course_completion_records
 where run_id in(select run from private.paths_steps) and user_id in(select user_id from private.paths_members)"#,
    ),
    Projection::new(
        "paths_grades",
        r#"select g.run_id,g.user_id,g.revision,g.released_at,r.policy_version,r.snapshot->>'percent' as percent,r.snapshot->>'passed' as passed
 from private.course_weighted_releases g join private.course_weighted_reviews r on r.run_id=g.run_id and r.user_id=g.user_id and r.revision=g.review_revision
 join private.paths_enrolments e on e.course_run_id=g.run_id and e.user_id=g.user_id
 join private.paths_members m on m.user_id=g.user_id
 where (select grades from private.paths_selected) and (m.user_id=auth.uid() or (select staff from private.paths_actor))
 and m.active and e.status in ('enrolled','completed') and g.run_id in(select run from private.paths_steps where published and archived_at is null)"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("path_lock_","(select writable from private.paths_actor)",&[
 ("identity","singleton","private.installation_identity","singleton","select,update(singleton)"),
 ("platform","singleton","private.platform_lms_settings","enabled","select,update(singleton)"),
 ("org","id","public.organisations","id=(select org from private.paths_actor) and archived_at is null and id in(select id from private.paths_orgs where manager)","select,update(id)"),
 ("profile","id","public.profiles","id=auth.uid() or id in(select user_id from private.paths_members where user_id=(select person from private.paths_actor))","select,update(id)"),
 ("role","user_id,role","public.user_roles","user_id=auth.uid() or user_id in(select user_id from private.paths_members where user_id=(select person from private.paths_actor))","select,update(user_id)"),
 ("client","organisation_id","public.client_organisation_memberships","organisation_id=(select org from private.paths_actor) and user_id=auth.uid() and removed_at is null","select,update(organisation_id)"),
 ("placement","user_id","private.company_participant_memberships","user_id=(select person from private.paths_actor) and organisation_id=(select org from private.paths_actor) and (select staff from private.paths_actor)","select,update(user_id)"),
 ("run","id","public.course_runs","organisation_id=(select org from private.paths_actor) and published and archived_at is null and organisation_id in(select id from private.paths_orgs where manager)","select,update(id)")
 ])?;
    c.install("path_write_","(select writable from private.paths_actor)",&[
 ("program","id,organisation_id,title,description,sequential,version,archived_at,path_rules","private.learning_programs","id=(select program from private.paths_actor) and organisation_id in(select id from private.paths_orgs where manager)","select,insert,update(title,description,sequential,version,archived_at,path_rules)"),
 ("steps","program_id,course_id,title,position","private.learning_program_courses","program_id in(select id from private.paths_selected where manager)","select,insert,delete"),
 ("curricula","program_id,revision,curriculum","private.learning_program_curriculum_revisions","program_id in(select id from private.paths_selected where manager)","insert"),
 ("member","program_id,user_id","private.learning_program_members","program_id in(select id from private.paths_selected where manager) and user_id=(select person from private.paths_actor)","select,update(user_id)"),
 ("exceptions","program_id,user_id,position,revision,active,reason,decided_by","private.learning_program_path_exceptions","program_id in(select id from private.paths_selected where manager) and user_id=(select person from private.paths_actor) and (select staff from private.paths_actor)","select,insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id in(select id from private.paths_selected where manager) and action in ('learning.program.saved','learning.program.prerequisite_changed','learning.program.curriculum_changed','learning.program.prerequisite_exception')","insert")
 ])
}
