//! Invoice review triage from original claims, actual assignment sessions
//! and pending receipts. A superseded date must not count twice.
use super::{
    super::{
        pricing::money,
        records::{cents, instant},
    },
    *,
};
pub(super) const MINE: &str = "/rest/v1/rpc/my_invoice_review_candidates";
pub(super) const QUEUE: &str = "/rest/v1/rpc/invoice_review_cases";
pub(super) const ASK: &str = "/rest/v1/rpc/request_invoice_review";
pub(super) const CLOSE: &str = "/rest/v1/rpc/resolve_invoice_review_request";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ask {
    p_claim_id: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Close {
    p_request_id: String,
    p_note: String,
}
pub(super) enum Request {
    Mine,
    Queue(Option<String>),
    Ask(Ask),
    Close(Close),
}
impl Request {
    pub(super) fn parse(path: &str, body: &[u8], query: Option<&str>) -> Option<Self> {
        if matches!(path, MINE | QUEUE) && !body.is_empty() {
            no_arguments(body)?
        }
        Some(match path {
            MINE if query.is_none() => Self::Mine,
            QUEUE => {
                let mut id = None;
                if let Some(raw) = query {
                    let mut pairs = form_urlencoded::parse(raw.as_bytes());
                    let (key, value) = pairs.next()?;
                    if key != "id" || pairs.next().is_some() {
                        return None;
                    }
                    let value = value.strip_prefix("eq.")?;
                    parse_uuid_bytes(value).ok()?;
                    id = Some(value.to_owned());
                }
                Self::Queue(id)
            }
            ASK if query.is_none() => Self::Ask(arguments(body)?),
            CLOSE if query.is_none() => Self::Close(arguments(body)?),
            _ => return None,
        })
    }
    pub(super) fn operation(&self) -> (&'static str, bool) {
        match self {
            Self::Mine => ("/rpc/my_invoice_review_candidates", false),
            Self::Queue(_) => ("/rpc/invoice_review_cases", false),
            Self::Ask(_) => ("/rpc/request_invoice_review", true),
            Self::Close(_) => ("/rpc/resolve_invoice_review_request", true),
        }
    }
    pub(super) async fn execute(self, db: &mut PgConnection) -> Result<Value> {
        let (teacher, finance): (bool, bool) =
            sqlx::query_as("select lecturer,finance from private.case_actor")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        match self {
            Self::Mine if teacher => candidates(db).await,
            Self::Ask(q) if teacher => ask(db, q).await,
            Self::Queue(filter) if finance => queue(db, filter).await,
            Self::Close(q) if finance => close(db, q).await,
            _ => Err(DENIED),
        }
    }
}
#[derive(Default)]
pub(in crate::invoice_repository) struct Schedule {
    pub(in crate::invoice_repository) end: Option<Timestamp>,
    released: bool,
    count: usize,
}
impl Schedule {
    pub(in crate::invoice_repository) fn reason(
        &self,
        status: &str,
        planned: usize,
    ) -> Option<&'static str> {
        match status {
            "cancelled" => Some("cancelled"),
            "confirmed" if self.count == 0 || self.count != planned => Some("schedule_mismatch"),
            "confirmed" if self.released => Some("partial_delivery"),
            _ => None,
        }
    }
}
pub(in crate::invoice_repository) async fn schedules(
    db: &mut PgConnection,
    ids: &[&str],
    history: bool,
) -> Result<BTreeMap<String, Schedule>> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows = bounded(
        sqlx::query_as::<_, (String, String, bool, bool)>(
            "select claim_id::text,ends_at::text,released_at is not null,superseded
        from private.case_sessions where claim_id=any($1::text[]::uuid[]) limit $2",
        )
        .bind(ids)
        .bind(LIMIT)
        .fetch_all(db)
        .await?,
    )?;
    let mut result = BTreeMap::<String, Schedule>::new();
    for (claim, end, released, superseded) in rows {
        if superseded && !history {
            continue;
        }
        let entry = result.entry(claim).or_default();
        entry.end = entry.end.max(Some(stamp(&end)?));
        entry.released |= released;
        entry.count += 1;
    }
    Ok(result)
}
pub(in crate::invoice_repository) async fn planned(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<BTreeMap<String, usize>> {
    let mut counts = BTreeMap::new();
    if !ids.is_empty() {
        let jobs=bounded(sqlx::query_scalar::<_,String>("select job_id::text from private.case_schedule where job_id=any($1::text[]::uuid[]) limit $2")
            .bind(ids).bind(LIMIT).fetch_all(db).await?)?;
        for id in jobs {
            *counts.entry(id).or_default() += 1;
        }
    }
    Ok(counts)
}
fn column<'a>(rows: &'a [PgRow], key: &str) -> Result<Vec<&'a str>> {
    Ok(rows
        .iter()
        .map(|r| r.try_get(key))
        .collect::<std::result::Result<Vec<_>, sqlx::Error>>()?)
}
async fn candidates(db: &mut PgConnection) -> Result<Value> {
    let rows=bounded(sqlx::query("select c.id::text,c.job_id::text,c.title,c.status::text,l.status::text as review_status,
        l.requested_at::text,l.resolution_note from private.case_claims c left join lateral
        (select r.status,r.requested_at,r.resolution_note from private.case_requests r where r.claim_id=c.id and r.mine
        order by r.requested_at desc,r.id desc limit 1) l on true where c.mine and not c.company_internal and not c.invoiced
        and c.status in ('confirmed','cancelled') order by c.created_at desc,c.id limit $1").bind(LIMIT).fetch_all(&mut *db).await?)?;
    let mut dates = schedules(db, &column(&rows, "id")?, false).await?;
    let planned = planned(db, &column(&rows, "job_id")?).await?;
    let mut items = Vec::new();
    for row in rows {
        let text = |key: &str| row.try_get::<&str, _>(key);
        let id = text("id")?;
        let job = text("job_id")?;
        let status = text("status")?;
        let schedule = dates.remove(id).unwrap_or_default();
        let Some(reason) = schedule.reason(status, planned.get(job).copied().unwrap_or_default())
        else {
            continue;
        };
        items.push(json!({"claim_id":id,"job_id":job,"title":text("title")?,"claim_status":status,"reason":reason,
            "review_status":row.try_get::<Option<&str>,_>("review_status")?,"resolution_note":row.try_get::<Option<&str>,_>("resolution_note")?,
            "requested_at":row.try_get::<Option<&str>,_>("requested_at")?.map(instant).transpose()?,"scheduled_end":schedule.end.map(utc)}));
    }
    Ok(Value::Array(items))
}
async fn queue(db: &mut PgConnection, filter: Option<String>) -> Result<Value> {
    let rows=bounded(sqlx::query("select r.id::text,r.claim_id::text,c.job_id::text,c.title,c.lecturer_id::text,c.display_name,
        r.reason,r.requested_at::text,c.total_amount::text,c.currency from private.case_requests r join private.case_claims c on c.id=r.claim_id
        where ($1::text is null or r.id=$1::text::uuid) and (r.status='pending' or r.outstanding)
        order by r.requested_at,r.id limit $2").bind(filter).bind(LIMIT).fetch_all(&mut *db).await?)?;
    let dates = schedules(db, &column(&rows, "claim_id")?, true).await?;
    let mut items = Vec::new();
    for r in rows {
        let text = |key: &str| r.try_get::<&str, _>(key);
        let claim = text("claim_id")?;
        items.push(json!({"id":text("id")?,"claim_id":claim,"job_id":text("job_id")?,"title":text("title")?,
            "lecturer_id":text("lecturer_id")?,"lecturer_name":text("display_name")?,"reason":text("reason")?,
            "requested_at":instant(text("requested_at")?)?,"scheduled_end":dates.get(claim).and_then(|d|d.end).map(utc),
            "accepted_total":money(i128::from(cents(text("total_amount")?)?))?,"currency":text("currency")?}));
    }
    Ok(Value::Array(items))
}
async fn record(db: &mut PgConnection, id: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query("insert into private.case_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
        .bind(action).bind(id).bind(details.to_string()).execute(db).await?;
    Ok(())
}
async fn ask(db: &mut PgConnection, q: Ask) -> Result<Value> {
    let claim = q.p_claim_id.to_ascii_lowercase();
    for id in [&claim, &q.p_request_id] {
        parse_uuid_bytes(id).map_err(|_| BAD)?;
    }
    if let Some((id, old)) = sqlx::query_as::<_, (String, String)>(
        "select id::text,claim_id::text from private.case_submit where request_id=$1::text::uuid",
    )
    .bind(&q.p_request_id)
    .fetch_optional(&mut *db)
    .await?
    {
        if old != claim {
            return Err(BAD);
        }
        return Ok(Value::String(id));
    }
    let (job,status,invoiced):(String,String,bool)=sqlx::query_as("select job_id::text,status::text,invoiced from private.case_claims where id=$1::text::uuid and mine and not company_internal")
        .bind(&claim).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if invoiced {
        return Err(BAD);
    }
    let dates = schedules(db, &[&claim], false)
        .await?
        .remove(&claim)
        .unwrap_or_default();
    let count = planned(db, &[&job]).await?.remove(&job).unwrap_or_default();
    let reason = dates.reason(&status, count).ok_or(BAD)?;
    if let Some(id)=sqlx::query_scalar("select id::text from private.case_submit where claim_id=$1::text::uuid and status='pending' for update")
        .bind(&claim).fetch_optional(&mut *db).await?{return Ok(Value::String(id))}
    let id: String = sqlx::query_scalar(
        "insert into private.case_submit(claim_id,requested_by,request_id,reason)
        values($1::text::uuid,auth.uid(),$2::text::uuid,$3) returning id::text",
    )
    .bind(&claim)
    .bind(q.p_request_id)
    .bind(reason)
    .fetch_one(&mut *db)
    .await?;
    record(
        db,
        &id,
        "invoice.review_requested",
        json!({"claim_id":claim,"job_id":job,"reason":reason}),
    )
    .await?;
    crate::invoice_repository::receipts::review(db, &id, false).await?;
    Ok(Value::String(id))
}
async fn close(db: &mut PgConnection, q: Close) -> Result<Value> {
    let id = q.p_request_id;
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    let note = q.p_note.trim_matches(' ');
    if !(10..=1000).contains(&note.chars().count()) {
        return Err(BAD);
    }
    let row=sqlx::query("select claim_id::text,reason,status,resolved_by=auth.uid() as mine,resolution_note from private.case_resolve where id=$1::text::uuid for update")
        .bind(&id).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    if row.try_get::<&str, _>("status")? == "resolved" {
        if row.try_get::<Option<bool>, _>("mine")? == Some(true)
            && row.try_get::<Option<&str>, _>("resolution_note")? == Some(note)
        {
            return Ok(Value::Null);
        }
        return Err(ReadError::Conflict);
    }
    let result=sqlx::query("update private.case_resolve set status='resolved',resolved_by=auth.uid(),resolved_at=$2::text::timestamptz,
        resolution_note=$3 where id=$1::text::uuid").bind(&id).bind(utc(Timestamp::now())).bind(note).execute(&mut *db).await?;
    if result.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    record(db,&id,"invoice.review_resolved",json!({"claim_id":row.try_get::<&str,_>("claim_id")?,"reason":row.try_get::<&str,_>("reason")?,"note":note})).await?;
    Ok(Value::Null)
}

pub(in crate::invoice_repository) async fn resolve(
    db: &mut PgConnection,
    id: String,
    note: String,
) -> Result<()> {
    close(
        db,
        Close {
            p_request_id: id,
            p_note: note,
        },
    )
    .await
    .map(|_| ())
}
