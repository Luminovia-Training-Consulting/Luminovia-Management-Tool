//! Same signed fee corrections for the dashboard, detail and export.
//! Selection always binds the requesting account, even for managers.
use super::amendments::ScopeFor;
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Detail {
    p_actor: String,
    p_job_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Fees {
    p_actor: String,
    p_job_ids: Vec<String>,
}

pub(super) async fn fees(db: &mut PgConnection, p: Fees) -> Result<Value> {
    if p.p_job_ids.len() > 250 {
        return Err(BAD);
    }
    let ids = p
        .p_job_ids
        .iter()
        .map(|x| id(x))
        .collect::<Result<Vec<_>>>()?;
    let actor = id(&p.p_actor)?;
    let rows = amendments::amounts(
        db,
        ScopeFor::OwnJobs {
            actor: &actor,
            jobs: &ids,
        },
    )
    .await?;
    let mut list = Vec::with_capacity(rows.len());
    for r in rows {
        let mut fee = amendments::total(&r)?;
        fee["job_id"] = json!(r.try_get::<&str, _>("job_id")?);
        list.push(fee);
    }
    Ok(Value::Array(list))
}

pub(super) async fn detail(db: &mut PgConnection, p: Detail) -> Result<Value> {
    let actor = id(&p.p_actor)?;
    let job = id(&p.p_job_id)?;
    let mut versions = amendments::latest(
        db,
        ScopeFor::OwnJobs {
            actor: &actor,
            jobs: std::slice::from_ref(&job),
        },
    )
    .await?;
    if versions.len() > 1 {
        return Err(STALE);
    }
    let Some((claim, version)) = versions.pop_first() else {
        return Ok(Value::Null);
    };
    let row = sqlx::query(amendments::OWN_DETAIL)
        .bind(&actor)
        .bind(&claim)
        .bind(version)
        .fetch_one(&mut *db)
        .await?;
    let slots = sqlx::query(
        "select id::text,starts_at::text,ends_at::text from private.planner_slots s
        where s.claim_id=$1::text::uuid order by s.starts_at,s.id limit 10001",
    )
    .bind(&claim)
    .fetch_all(db)
    .await?;
    if slots.len() > 10000 {
        return Err(INVALID);
    }
    let mut sessions = Vec::with_capacity(slots.len());
    for r in slots {
        sessions.push(json!({"id":r.try_get::<&str,_>("id")?,"claim_id":claim,"released_at":null,
            "starts_at":instant(r.try_get("starts_at")?)?,"ends_at":instant(r.try_get("ends_at")?)?}));
    }
    let mut data = json!({"id":claim,"job_id":job,"lecturer_id":actor,"status":"confirmed",
        "created_at":instant(row.try_get("created_at")?)?,"terms_version":row.try_get::<i32,_>("terms_version")?,
        "assignment_sessions":sessions});
    discovery::references::accepted_fee(&row, &mut data)?;
    Ok(data)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cases {
    p_actor: String,
    p_page: Option<u32>,
}

pub(super) async fn cases(db: &mut PgConnection, p: Cases) -> Result<Value> {
    let actor = id(&p.p_actor)?;
    let mut list = Vec::new();
    if let Some(page) = p.p_page {
        let rows=sqlx::query("select e.id::text,e.claim_id::text,e.event_type,e.created_at::text,e.job_id::text,e.title,e.time_zone
            from private.discovery_case_history e where auth.uid()=$1::text::uuid order by e.created_at desc,e.id desc limit 26 offset $2")
            .bind(actor).bind(i64::from(page)*25).fetch_all(db).await?;
        for r in rows {
            list.push(json!({"id":r.try_get::<&str,_>("id")?,"claim_id":r.try_get::<&str,_>("claim_id")?,
                "event_type":r.try_get::<&str,_>("event_type")?,"created_at":instant(r.try_get("created_at")?)?,
                "job_claims":{"job_id":r.try_get::<&str,_>("job_id")?,
                    "jobs":{"title":r.try_get::<&str,_>("title")?,"time_zone":r.try_get::<&str,_>("time_zone")?}}}));
        }
    } else {
        let rows = sqlx::query(
            "select c.job_id::text,c.title,c.time_zone from private.discovery_assignment c
            join private.reader_customer_jobs j on j.id=c.job_id
            where exists(select from private.planner_slots s where s.lecturer_id=$1::text::uuid
             and s.claim_id=c.id and s.starts_at>$2::text::timestamptz)
            order by c.created_at desc,c.id desc limit 100",
        )
        .bind(actor)
        .bind(jiff::Timestamp::now().to_string())
        .fetch_all(db)
        .await?;
        for r in rows {
            list.push(json!({"job_id":r.try_get::<&str,_>("job_id")?,
                "jobs":{"title":r.try_get::<&str,_>("title")?,"time_zone":r.try_get::<&str,_>("time_zone")?}}));
        }
    }
    Ok(Value::Array(list))
}
