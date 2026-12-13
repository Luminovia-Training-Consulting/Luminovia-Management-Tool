use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "market_actor",
        r#"select id, exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) teacher,
 exists(select from private.reader_grants where permission='jobs.manage') manager
 from private.reader_identity where operational and exists(select from private.reader_installation where edition='internal')"#,
    ),
    Projection::new(
        "market_views",
        r#"select id,name,filters,version,created_at,updated_at from private.saved_job_views
 where user_id=(select id from private.market_actor where teacher or manager)"#,
    ),
    Projection::new(
        "market_preferences",
        r#"select version,delivery_formats,teaching_languages,teaching_days,teaching_start,teaching_end,urgent_cover
 from private.lecturer_matching_preferences where user_id=(select id from private.market_actor where teacher)"#,
    ),
    Projection::new(
        "market_requirements",
        r#"select j.id,j.status,j.lifecycle_version,r.qualification_topics,r.teaching_languages,r.document_evidence_required
 from public.jobs j left join private.job_matching_requirements r on r.job_id=j.id where (select manager from private.market_actor)"#,
    ),
    Projection::new(
        "market_topics",
        r#"select id from public.topics where archived_at is null and (select manager from private.market_actor)"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("market_","exists(select from private.market_actor where teacher or manager)",&[
 ("lock_profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("write_views","id,user_id,name,filters,version,created_at,updated_at","private.saved_job_views","user_id=auth.uid()","select,insert(id,user_id,name,filters),update(name,filters,version,updated_at),delete")
 ])?;
    c.install("market_write_","(select teacher from private.market_actor)",&[
 ("preferences","user_id,version,delivery_formats,teaching_languages,teaching_days,teaching_start,teaching_end,urgent_cover","private.lecturer_matching_preferences","user_id=auth.uid()","select,insert,update(version,delivery_formats,teaching_languages,teaching_days,teaching_start,teaching_end,urgent_cover)")
 ])?;
    c.install("market_write_","(select manager from private.market_actor)",&[
 ("jobs","id,lifecycle_version","public.jobs","status='draft'","select,update(lifecycle_version)"),
 ("requirements","job_id,qualification_topics,teaching_languages,document_evidence_required","private.job_matching_requirements","exists(select from public.jobs j where j.id=job_id and j.status='draft')","select,insert,update(qualification_topics,teaching_languages,document_evidence_required)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='job.matching_requirements_changed'","insert")
 ])
}
