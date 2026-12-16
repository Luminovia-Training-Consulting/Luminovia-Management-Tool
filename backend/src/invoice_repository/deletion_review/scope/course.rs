use super::super::key_filter::Keys;
use super::*;
pub(super) async fn run(db: &mut PgConnection, c: &Catalog, a: &Actor, id: &str) -> Result<Scope> {
    let mut s = Scope::base(c, "course_run", id)?;
    let jobs = links_dao::jobs(db, id).await?;
    // Keep these facts in one snapshot. A filled job and a job with any
    // claim history both require the conservative scope, even after release.
    let facts = links_dao::facts(db, id).await?;
    let has = |field: &str| facts.try_get::<bool, _>(field);
    let graded = has("evaluations")? || has("exam_results")?;
    let claimed = has("filled")? || has("claims")?;
    let unused_policy = has("policy")? && !has("exemptions")? && !has("reviews")?;
    let sessions = Key::CourseRun.one(id);
    if !graded {
        if jobs.is_empty() && !has("archived")? && !has("published")? {
            s.add("public.course_sessions", &sessions);
        }
        if !claimed {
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
        let [claims, rooms] = links_dao::course_links(db, id).await?;
        job::children(db, c, &mut s, &jobs, &claims, &rooms, false).await?;
        let job_keys = Keys::new(&jobs);
        if !jobs.is_empty() {
            s.add("private.job_dispatch", Key::Job.many(&job_keys));
        }
        if !claims.is_empty() {
            let claim_keys = Keys::new(&claims);
            s.add(
                "private.claim_revenue_ledger",
                key_filter::course_ledger(&claim_keys, &job_keys),
            );
            s.add(
                "private.company_lecturer_decisions",
                Key::Claim.many(&claim_keys),
            );
        }
        s.merge();
    }
    s.academic();
    if unused_policy {
        s.add(
            "private.course_weighted_policies",
            format!("x.run_id = '{id}'::uuid"),
        );
    }
    s.add(
        "private.training_course_copy_requests",
        Key::TargetRun.one(id),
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
    for &(table, relation) in relations::OWNED {
        let filter = match relation {
            relations::Link::Direct(key) => key.one(id),
            relations::Link::Session => format!(
                "x.course_session_id in (select id from public.course_sessions where course_run_id='{id}'::uuid)"
            ),
        };
        s.add(table, filter);
    }
    for job in jobs {
        s.0.extend(job::run(db, c, a, &job).await?.0);
    }
    c.freeze(db, &mut s).await?;
    Ok(s)
}
