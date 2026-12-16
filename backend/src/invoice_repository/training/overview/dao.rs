//! Bounded card and metadata reads. Visit schedule rows as they arrive.
use super::{PgConnection, ReadError, Timestamp, utc};
use crate::invoice_repository::period::stamp;
use sqlx::Row;

pub(super) struct Run {
    pub id: String,
    pub title: String,
    pub company: Option<String>,
    pub name: Option<String>,
    pub zone: Option<String>,
}
type Card = (String, String, Option<String>);
impl From<Card> for Run {
    fn from((id, title, company): Card) -> Self {
        Self {
            id,
            title,
            company,
            name: None,
            zone: None,
        }
    }
}
pub(super) async fn cards(db: &mut PgConnection, ids: &[String]) -> Result<Vec<Run>, ReadError> {
    let rows=sqlx::query_as::<_,Card>("select id::text,title,organisation_id::text from private.readiness_runs where id=any($1::text[]::uuid[])").bind(ids).fetch_all(db).await?;
    Ok(rows.into_iter().map(Run::from).collect())
}
pub(super) async fn next(
    db: &mut PgConnection,
    job: &str,
    now: Timestamp,
    cutoff: Timestamp,
) -> Result<Vec<Run>, ReadError> {
    let row=sqlx::query_as::<_,Card>("select id::text,title,organisation_id::text from private.readiness_runs r
 where exists(select from private.readiness_next_jobs j where j.run_id=r.id and j.job_id=$1::text::uuid and j.ends_at>$2::text::timestamptz)
 and (not exists(select from private.training_slots s where s.run_id=r.id)
 or exists(select from private.training_slots s where s.run_id=r.id and s.ends_at>=$3::text::timestamptz)) limit 1")
 .bind(job).bind(now.to_string()).bind(cutoff.to_string()).fetch_optional(db).await?;
    Ok(row.into_iter().map(Run::from).collect())
}
pub(super) async fn starts(
    db: &mut PgConnection,
    cutoff: Timestamp,
    mut visit: impl FnMut(&str, Option<Timestamp>),
) -> Result<(), ReadError> {
    let mut rows=sqlx::query("select r.id::text,s.starts_at::text
        from private.readiness_runs r left join private.training_slots s on s.run_id=r.id
        where not exists(select from private.training_slots x where x.run_id=r.id)
        or exists(select from private.training_slots x where x.run_id=r.id and x.ends_at>=$1::text::timestamptz)
        order by r.id").bind(utc(cutoff)).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        visit(
            row.try_get("id")?,
            row.try_get::<Option<&str>, _>("starts_at")?
                .map(stamp)
                .transpose()?,
        );
    }
    Ok(())
}
pub(super) async fn details(db: &mut PgConnection, ids: &[String]) -> Result<Vec<Run>, ReadError> {
    let rows = sqlx::query_as::<_, (String, String, Option<String>, Option<String>, String)>(
        "select r.id::text,r.title,r.organisation_id::text,r.organisation_name,r.time_zone
        from unnest($1::text[]::uuid[]) with ordinality picked(id,pos)
        join private.readiness_runs r on r.id=picked.id order by picked.pos",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, title, company, name, zone)| Run {
            id,
            title,
            company,
            name,
            zone: Some(zone),
        })
        .collect())
}
