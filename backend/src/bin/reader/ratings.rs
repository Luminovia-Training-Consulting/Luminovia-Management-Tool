use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "class_claims",
        r#"select c.id,c.job_id,j.course_run_id course_id,d.class_id,d.organisation_id
 from public.job_claims c join private.reader_unblocked_jobs j on j.id=c.job_id
 join public.course_runs r on r.id=j.course_run_id and r.archived_at is null
 join private.job_dispatch d on d.job_id=j.id and d.organisation_id=r.organisation_id
 join public.organisations o on o.id=d.organisation_id and o.archived_at is null
 join private.course_classes cl on cl.id=d.class_id and cl.organisation_id=o.id
 where c.status='confirmed' and c.lecturer_id=auth.uid() and (select edition='internal' from private.reader_installation)
 and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.reader_fenced_runs f where f.id=r.id)
 and not exists(select from private.deletion_operations op where op.target_id=j.id and op.kind='job')"#,
    ),
    Projection::new(
        "class_slots",
        r#"select s.claim_id,s.ends_at from public.assignment_sessions s join private.class_claims a on a.id=s.claim_id"#,
    ),
    Projection::new(
        "class_scope",
        r#"select c.id,c.organisation_id,d.id is not null company from private.course_classes c
 left join private.class_directory d on d.id=c.organisation_id where d.id is not null or exists(select from private.class_claims a where a.class_id=c.id)"#,
    ),
    Projection::new(
        "class_ratings",
        r#"select e.id,e.score,e.comment,e.run_id,e.subject_id class_id,e.version,e.user_id=auth.uid() mine,e.available_via_dispatch,
 exists(select from private.profile_premium p where p.id=c.organisation_id) premium
 from private.course_evaluations e join private.class_scope c on c.id=e.subject_id
 join public.course_runs r on r.id=e.run_id and r.organisation_id=c.organisation_id and r.archived_at is null
 where e.subject_kind='class' and e.rater_role='lecturer' and (e.available_via_dispatch or e.user_id=auth.uid() or exists(select from private.profile_premium p where p.id=c.organisation_id))"#,
    ),
    Projection::new(
        "class_comments",
        r#"select n.id,n.class_id,n.comment from private.company_class_notes n join private.class_scope c on c.id=n.class_id and c.organisation_id=n.organisation_id"#,
    ),
];
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("class_vote_","current_setting('request.path',true)='/rpc/save_job_class_rating'",&[
 ("job","id","public.jobs","id in(select job_id from private.class_claims)","select,update(id)"),
 ("course","id","public.course_runs","id in(select course_id from private.class_claims)","select,update(id)"),
 ("company","id","public.organisations","id in(select organisation_id from private.class_claims)","select,update(id)"),
 ("claim","id","public.job_claims","id in(select id from private.class_claims)","select,update(id)"),
 ("slots","id,claim_id","public.assignment_sessions","claim_id in(select id from private.class_claims)","select,update(id)"),
 ("own","id,run_id,subject_id,available_via_dispatch","private.course_evaluations","user_id=auth.uid() and rater_role='lecturer' and subject_kind='class' and exists(select from private.class_claims a where a.course_id=course_evaluations.run_id and a.class_id=course_evaluations.subject_id)","select,update(available_via_dispatch)")
 ])
}
