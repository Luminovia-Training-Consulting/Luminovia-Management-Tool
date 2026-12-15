//! Windowed personal calendar and assignment links. Only the authenticated
//! owner's active assignment intervals are visible, never claim pricing.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Personal,
    Assignments,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Page {
    p_actor: String,
    p_kind: Kind,
    p_from: String,
    p_to: String,
    p_after_at: Option<String>,
    p_after_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct First {
    p_actor: String,
    p_job_id: String,
}

pub(in super::super) async fn first(db: &mut PgConnection, p: First) -> Result<Value> {
    let start = crate::invoice_repository::period::first_session_start(
        db,
        sqlx::query(
            "select starts_at::text from private.planner_slots s
        where s.lecturer_id=$1::text::uuid and s.job_id=$2::text::uuid",
        )
        .bind(key(&p.p_actor)?)
        .bind(key(&p.p_job_id)?),
    )
    .await?;
    Ok(json!(start.map(utc)))
}

pub(in super::super) async fn page(db: &mut PgConnection, p: Page) -> Result<Value> {
    let (from, to) = range(&p.p_from, &p.p_to)?;
    if p.p_after_at.is_some() != p.p_after_id.is_some() {
        return Err(BAD);
    }
    let after = p.p_after_at.as_deref().map(moment).transpose()?.map(utc);
    let cursor = p.p_after_id.as_deref().map(key).transpose()?;
    let sql = match p.p_kind {
        Kind::Personal=>"select e.id::text,e.user_id::text,e.title,e.description,e.meeting_url,e.starts_at::text,e.ends_at::text,
            e.time_zone,e.recurrence_series_id::text,e.edit_version from private.planner_personal e
            where e.user_id=$1::text::uuid and e.starts_at<$3::text::timestamptz and e.ends_at>$2::text::timestamptz
            and ($4::text is null or (e.starts_at,e.id)>($4::text::timestamptz,$5::text::uuid))
            order by e.starts_at,e.id limit 251",
        Kind::Assignments=>"select s.id::text,s.job_id::text,s.starts_at::text,s.ends_at::text from private.planner_slots s
            where s.lecturer_id=$1::text::uuid and s.starts_at<$3::text::timestamptz and s.ends_at>$2::text::timestamptz
            and ($4::text is null or (s.starts_at,s.id)>($4::text::timestamptz,$5::text::uuid))
            order by s.starts_at,s.id limit 251",
    };
    let rows = sqlx::query(sql)
        .bind(key(&p.p_actor)?)
        .bind(from)
        .bind(to)
        .bind(after)
        .bind(cursor)
        .fetch_all(db)
        .await?;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows.iter().take(250) {
        let mut item = json!({"id":text(r,"id")?,"starts_at":instant(text(r,"starts_at")?)?,"ends_at":instant(text(r,"ends_at")?)?});
        match p.p_kind {
            Kind::Personal => {
                for field in [
                    "title",
                    "user_id",
                    "description",
                    "meeting_url",
                    "time_zone",
                    "recurrence_series_id",
                ] {
                    item[field] = json!(r.try_get::<Option<&str>, _>(field)?);
                }
                item["edit_version"] = json!(r.try_get::<i32, _>("edit_version")?);
            }
            Kind::Assignments => item["job_claims"] = json!({"job_id":text(r,"job_id")?}),
        }
        items.push(item);
    }
    Ok(json!({"items":items,"has_more":rows.len()>250}))
}
