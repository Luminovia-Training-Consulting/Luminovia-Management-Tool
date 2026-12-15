//! Authorisation is applied independently for every resource. In particular,
//! a role granting catalogue access does not imply access to every label.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "target_catalogue_actor",
        r#"select a.id,a.lms,a.jobs,a.companies,a.courses,a.users,a.roles,a.admin,a.management,
 current_setting('luminovia.target_kind',true) kind,
 exists(select from private.reader_grants where permission='taxonomy.manage') taxonomy,
 exists(select from private.reader_grants where permission='announcements.manage') announcements
 from private.catalogue_actor a where (a.owner or a.admin or a.management)
 and current_setting('request.path',true)='/rpc/platform_json_targets'"#,
    ),
    Projection::new(
        "target_course_times",
        r#"select s.course_run_id,s.starts_at from public.course_sessions s
 join public.course_runs r on r.id=s.course_run_id join public.course_templates t on t.id=r.template_id
 cross join private.target_catalogue_actor a where a.kind='course_run' and a.courses"#,
    ),
    Projection::new(
        "target_catalogue_fields_v3",
        r#"
 select o.id,o.name label,null::text as secondary from public.organisations o cross join private.target_catalogue_actor a
 where (a.kind='company' and a.companies)
 or (a.kind='company_lms' and a.lms and o.archived_at is null and ((a.companies and (a.admin or a.management))
 or o.id in(select organisation_id from private.dashboard_memberships)))
 or (a.kind='company_dispatch_settings' and o.archived_at is null and (a.jobs or a.companies
 or o.id in(select organisation_id from private.dashboard_memberships)))
 union all
 select t.id,t.title,null from public.course_templates t cross join private.target_catalogue_actor a
 where a.kind='course_template' and a.courses
 union all
 select r.id,t.title,null
 from public.course_runs r join public.course_templates t on t.id=r.template_id cross join private.target_catalogue_actor a
 where a.kind='course_run' and a.courses
 union all
 select j.id,j.title,null from public.jobs j cross join private.target_catalogue_actor a where a.kind='job' and a.jobs
 union all
 select p.id,p.display_name::text,null
 from public.profiles p cross join private.target_catalogue_actor a
 where a.kind='lecturer' and a.users and a.roles and p.active and p.id<>a.id
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))
 and (a.admin or (a.management and not exists(select from public.user_roles u where u.user_id=p.id and u.role in ('admin','management'))))
 union all
 select t.id,t.label_de,t.label_en from public.topics t cross join private.target_catalogue_actor a
 where a.kind='taxonomy_topic' and a.taxonomy
 union all
 select c.id,c.name,null from private.course_classes c join public.organisations o on o.id=c.organisation_id and o.archived_at is null
 cross join private.target_catalogue_actor a
 where a.kind='company_class' and a.lms and (a.jobs or a.companies or c.organisation_id in(select organisation_id from private.reader_lms_clients))
 union all
 select c.id,c.name,null from public.organisation_contacts c cross join private.target_catalogue_actor a
 where a.kind='company_contact' and a.companies
 union all
 select p.id,p.title,null from private.learning_programs p join public.organisations o on o.id=p.organisation_id and o.archived_at is null
 cross join private.target_catalogue_actor a
 where a.kind='learning_program' and a.lms and (a.courses or p.organisation_id in(select organisation_id from private.reader_lms_clients))
 union all
 select v.id,v.details->>'name',null from private.training_venues v join public.organisations o on o.id=v.organisation_id and o.archived_at is null
 cross join private.target_catalogue_actor a where a.kind='training_venue' and a.courses
 union all
 select t.id,t.title,null from private.work_task_templates t join private.target_catalogue_actor a on a.id=t.creator_id
 where a.kind='work_template' and (not t.shared or a.jobs)
 union all
 select p.id,p.name,null from private.training_operational_presets p join public.organisations o on o.id=p.organisation_id and o.archived_at is null
 cross join private.target_catalogue_actor a where a.kind='training_operational_preset' and a.courses
 union all
 select n.id,d.title_de,d.title_en from private.portal_announcements n
 join private.announcement_revisions d on d.id=n.draft_revision_id cross join private.target_catalogue_actor a
 where a.kind in ('announcement_draft','announcement_publication') and a.announcements"#,
    ),
];
