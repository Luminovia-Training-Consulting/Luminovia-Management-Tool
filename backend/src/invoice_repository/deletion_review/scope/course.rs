use super::*;
pub(super) async fn run(db: &mut PgConnection, c: &Catalog, a: &Actor, id: &str) -> Result<Scope> {
    let mut s = Scope::base(c, "course_run", id)?;
    let jobs=ids(db,"select id::text from public.jobs where course_run_id=$1::text::uuid order by id limit 50001",id).await?;
    let facts=sqlx::query("select not published and archived_at is null as draft,
 exists(select from private.course_evaluations e where e.run_id=r.id) or exists(select from private.course_exam_results e where e.run_id=r.id) as graded,
 exists(select from public.jobs j where j.course_run_id=r.id and (j.status='filled' or exists(select from public.job_claims c where c.job_id=j.id))) as claimed,
 exists(select from private.course_weighted_policies p where p.run_id=r.id) and not exists(select from private.course_weighted_exemptions e where e.run_id=r.id) and not exists(select from private.course_weighted_reviews w where w.run_id=r.id) as unused
 from public.course_runs r where r.id=$1::text::uuid").bind(id).fetch_one(&mut *db).await?;
    let sessions = format!("x.course_run_id='{id}'::uuid");
    if !facts.try_get::<bool, _>("graded")? {
        if facts.try_get::<bool, _>("draft")? && jobs.is_empty() {
            s.add("public.course_sessions", &sessions);
        }
        if !facts.try_get::<bool, _>("claimed")? {
            if s.selector("public.course_sessions").is_none() {
                s.add("public.course_sessions", &sessions);
            }
            for job in &jobs {
                s.0.extend(Scope::base(c, "job", job)?.0)
            }
            s.merge();
        }
        if s.selector("public.course_sessions").is_none() {
            s.add("public.course_sessions", &sessions);
        }
        if s.selector("public.jobs").is_none() {
            for job in &jobs {
                s.0.extend(Scope::base(c, "job", job)?.0)
            }
        }
        let mut rows = sqlx::query_as::<_, (i32, String)>(
            "select 0 as kind, id::text from (
                 select c.id from public.job_claims c join public.jobs j on j.id=c.job_id
                 where j.course_run_id=$1::text::uuid limit 50001
             ) claims
             union all
             select 1 as kind, id::text from (
                 select r.id from public.chat_rooms r where
                  (kind='lecturer_course' and job_id in(select id from public.jobs where course_run_id=$1::text::uuid) and (course_run_id is null or course_run_id=$1::text::uuid))
                  or (kind='participant_course' and course_run_id=$1::text::uuid and job_id is null)
                 limit 50001
             ) rooms",
        )
        .bind(id)
        .fetch(&mut *db);
        let mut groups = KeyGroups::<2>::new();
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            groups.push(row?)?;
        }
        drop(rows);
        let [claims, rooms] = groups.sorted();
        job::children(db, c, &mut s, &jobs, &claims, &rooms, false).await?;
        if !jobs.is_empty() {
            s.add(
                "private.job_dispatch",
                format!("x.job_id=any({})", array(&jobs)),
            );
        }
        if !claims.is_empty() {
            s.add(
                "private.claim_revenue_ledger",
                format!(
                    "x.claim_id=any({}) and x.job_id=any({})",
                    array(&claims),
                    array(&jobs)
                ),
            );
            s.add(
                "private.company_lecturer_decisions",
                format!("x.claim_id=any({})", array(&claims)),
            );
        }
        s.merge();
    }
    s.academic();
    if facts.try_get::<bool, _>("unused")? {
        s.add(
            "private.course_weighted_policies",
            format!("x.run_id = '{id}'::uuid"),
        );
    }
    s.add(
        "private.training_course_copy_requests",
        format!("x.target_run_id='{id}'::uuid"),
    );
    s.drafts();
    let run = s.selector("public.course_runs").ok_or(INVALID)?;
    s.add(
        "private.training_control_escalations",
        format!("x.run_id in (select x.id from public.course_runs x where {run})"),
    );
    s.receipts();
    s.add("public.course_sessions", sessions);
    s.add(
        "private.course_resources",
        format!("x.run_id='{id}'::uuid and x.category='material'"),
    );
    s.add("private.course_material_metadata_revisions",format!("x.resource_id in (select id from private.course_resources where run_id='{id}'::uuid and category='material')"));
    for &(t, k, session) in relations::OWNED {
        s.add(t,if session{format!("x.{k} in (select id from public.course_sessions where course_run_id='{id}'::uuid)")}else{format!("x.{k}='{id}'::uuid")});
    }
    for job in jobs {
        s.0.extend(job::run(db, c, a, &job).await?.0);
    }
    c.freeze(db, &mut s).await?;
    Ok(s)
}
