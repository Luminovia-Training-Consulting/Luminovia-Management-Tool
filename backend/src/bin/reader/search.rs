//! Search reads only fields the caller may match. Undisclosed organisation
//! names are removed before matching, including delayed job disclosures.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "search_actor",
        r#"select a.id,a.operational,a.participant,
 exists(select from private.reader_grants where permission='courses.manage') as courses,
 exists(select from private.reader_grants where permission='organisations.manage') as companies,
 exists(select from private.reader_grants where permission='wiki.manage') as wiki,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer','admin','owner','management')) as staff
 from private.reader_identity a where (a.operational or a.participant) and (select edition='internal' from private.reader_installation)
 and current_setting('request.path',true)='/rpc/unified_search'"#,
    ),
    Projection::new(
        "search_jobs",
        r#"select j.id,j.title,j.description,
 case when exists(select from private.reader_customer_jobs x where x.id=j.id) then j.customer_name else '' end as customer
 from private.reader_visible_jobs v join public.jobs j on j.id=v.id where (select operational from private.search_actor)"#,
    ),
    Projection::new(
        "search_wiki",
        r#"select p.id,v.title,v.locale,v.content_text
 from private.search_actor a join public.wiki_pages p on a.staff and a.operational and not p.archived
 join public.wiki_revisions v on v.page_id=p.id and v.version=case when p.owner_id=a.id or a.wiki then p.current_version else p.published_version end"#,
    ),
    Projection::new(
        "search_threads",
        r#"select t.id,t.title from public.forum_threads t
 where not t.archived and (select operational and staff from private.search_actor)"#,
    ),
    Projection::new(
        "search_posts",
        r#"select p.thread_id,p.content_text from public.forum_posts p
 join private.search_threads t on t.id=p.thread_id where p.deleted_at is null"#,
    ),
    Projection::new(
        "search_people",
        r#"select p.id,p.display_name,p.bio_de,p.bio_en from private.profile_people a
 join public.profiles p on p.id=a.id and p.active where (select operational from private.search_actor)
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer','admin','owner','management'))"#,
    ),
    // Archived runs can establish client visibility, but are never course results.
    Projection::new(
        "search_runs",
        r#"select r.id,r.organisation_id,r.template_id,r.archived_at,
 exists(select from private.reader_customer_runs d where d.id=r.id) as disclosed,
 exists(select from private.profile_premium p where p.id=r.organisation_id) as premium
 from private.search_actor a cross join public.course_runs r
 where a.courses or exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id)
 or (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
 and exists(select from public.jobs j join public.job_claims c on c.job_id=j.id
 where j.course_run_id=r.id and c.lecturer_id=a.id and c.status='confirmed'))
 or (r.archived_at is null and exists(select from private.profile_premium p where p.id=r.organisation_id)
 and exists(select from public.course_enrolments e join public.user_roles u on u.user_id=e.user_id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=e.user_id and m.organisation_id=r.organisation_id and m.status='active'
 where e.user_id=a.id and e.course_run_id=r.id and e.status in ('enrolled','completed')))"#,
    ),
    Projection::new(
        "search_courses",
        r#"select r.id,r.premium,t.title,t.description,coalesce(o.name,'') as customer
 from private.search_runs r join public.course_templates t on t.id=r.template_id
 left join public.organisations o on r.disclosed and o.id=r.organisation_id where r.archived_at is null"#,
    ),
    Projection::new(
        "search_clients",
        r#"select o.id,o.name,a.companies as manager,
 exists(select from private.dashboard_memberships m where m.organisation_id=o.id) as member
 from private.search_actor a cross join public.organisations o where a.operational and o.archived_at is null
 and (a.companies or exists(select from private.dashboard_memberships m where m.organisation_id=o.id)
 or exists(select from private.search_runs r where r.organisation_id=o.id and r.disclosed))"#,
    ),
    Projection::new(
        "search_contracts",
        r#"select c.id,c.title from private.search_actor a cross join public.contracts c
 where a.operational and (c.user_id=a.id or exists(select from private.reader_grants where permission in ('contracts.read','contracts.manage')))"#,
    ),
    Projection::new(
        "search_finance",
        r#"select i.id,i.number,i.currency from private.search_actor a cross join public.invoices i
 where a.operational and (i.user_id=a.id or exists(select from private.reader_grants where permission='finance.manage'))"#,
    ),
];
