//! Same signed fee corrections for the dashboard, detail and export.
//! Selection always binds the requesting account, even for managers.
use super::amendments::ScopeFor;
use super::*;
mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "MyJobAllocationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Detail {
    p_actor: String,
    p_job_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "MyAssignmentFeesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Fees {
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
    let row = dao::detail(db, &actor, &claim, version).await?;
    let slots = dao::slots(db, &claim).await?;
    if slots.len() > 10000 {
        return Err(INVALID);
    }
    let mut sessions = Vec::with_capacity(slots.len());
    for (id, start, end) in slots {
        sessions.push(json!({"id":id,"claim_id":claim,"released_at":null,
            "starts_at":instant(&start)?,"ends_at":instant(&end)?}));
    }
    let mut data = json!({"id":claim,"job_id":job,"lecturer_id":actor,"status":"confirmed",
        "created_at":instant(row.try_get("created_at")?)?,"terms_version":row.try_get::<i32,_>("terms_version")?,
        "assignment_sessions":sessions});
    discovery::references::accepted_fee(&row, &mut data)?;
    Ok(data)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AssignmentCaseRowsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Cases {
    p_actor: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_page: Option<u32>,
}

pub(super) async fn cases(db: &mut PgConnection, p: Cases) -> Result<Value> {
    let actor = id(&p.p_actor)?;
    let mut list = Vec::new();
    if let Some(page) = p.p_page {
        for (id, claim, event, at, job, title, zone) in dao::history(db, &actor, page).await? {
            list.push(
                json!({"id":id,"claim_id":claim,"event_type":event,"created_at":instant(&at)?,
                "job_claims":{"job_id":job,"jobs":{"title":title,"time_zone":zone}}}),
            );
        }
    } else {
        for (id, title, zone) in dao::upcoming(db, &actor, jiff::Timestamp::now()).await? {
            list.push(json!({"job_id":id,"jobs":{"title":title,"time_zone":zone}}));
        }
    }
    Ok(Value::Array(list))
}
