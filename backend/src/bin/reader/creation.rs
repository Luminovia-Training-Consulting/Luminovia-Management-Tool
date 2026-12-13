//! Data for a draft based on an existing course. The source fingerprint is
//! computed from the same materialized facts that are returned to the editor.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "creation_source",
        r#"select r.id,r.template_id,t.building_block_id,t.building_block_source_id,t.title,t.description,t.syllabus,t.prerequisites,
 r.organisation_id,o.name as customer_name,r.delivery_type,r.venue,r.time_zone,r.own_lecturers_only,
 exists(select from private.company_lecturers l join public.profiles p on p.id=l.lecturer_id and p.active
 join public.user_roles u on u.user_id=p.id and u.role in ('lecturer','senior_lecturer') where l.organisation_id=r.organisation_id) as roster
 from public.course_runs r join public.course_templates t on t.id=r.template_id left join public.organisations o on o.id=r.organisation_id
 where r.archived_at is null and t.archived_at is null and o.archived_at is null and (select manager from private.market_actor)
 and exists(select from private.reader_grants where permission='courses.manage')"#,
    ),
    Projection::new(
        "creation_topics",
        r#"select s.id,t.topic_id from private.creation_source s join public.course_template_topics t on t.template_id=s.template_id"#,
    ),
    Projection::new(
        "creation_times",
        r#"select t.id,t.course_run_id,t.starts_at,t.ends_at from public.course_sessions t join private.creation_source s on s.id=t.course_run_id"#,
    ),
];
