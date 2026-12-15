use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_payload: Details,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Details {
    country: Option<String>,
    teaching_experience: Option<String>,
    #[serde(default)]
    languages: Vec<String>,
    #[serde(default)]
    labels: Vec<String>,
}

fn labels(values: Vec<String>, limit: usize, width: usize) -> Result<Vec<String>> {
    if values.len() > limit {
        return Err(BAD);
    }
    let mut entries = std::collections::BTreeMap::new();
    for raw in values {
        let s = raw.trim_matches(' ');
        if !(1..=width).contains(&s.chars().count()) || s.chars().any(char::is_control) {
            return Err(BAD);
        }
        let key = s.to_lowercase();
        let value = entries.entry(key).or_insert_with(|| s.to_owned());
        if s < value.as_str() {
            *value = s.to_owned()
        }
    }
    Ok(entries.into_values().collect())
}
pub(super) async fn save(db: &mut PgConnection, q: Save) -> Result<Value> {
    let p = q.p_payload;
    let country = p.country.unwrap_or_default();
    let experience = p.teaching_experience.unwrap_or_default();
    if country.chars().count() > 100 || experience.chars().count() > 4000 {
        return Err(BAD);
    }
    let languages = labels(p.languages, 15, 50)?;
    let labels = labels(p.labels, 20, 40)?;
    use crate::invoice_repository::business_activity as activity;
    // A unique-key conflict chooses the update path without a racy existence read.
    let write = |statement: &'static str| {
        sqlx::query(statement)
            .bind(country.trim_matches(' '))
            .bind(&languages)
            .bind(&experience)
            .bind(&labels)
    };
    if write(activity::CREATED_PROFILES_WRITE_DETAILS)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        if write(activity::UPDATED_PROFILES_WRITE_DETAILS)
            .bind(crate::invoice_repository::period::write_time())
            .fetch_optional(&mut *db)
            .await?
            .is_none()
        {
            return Err(ReadError::Conflict);
        }
    }
    sqlx::query(crate::admin_activity::PROFILES_WRITE_AUDIT)
        .execute(db)
        .await?;
    Ok(Value::Null)
}
async fn minutes(db: &mut PgConnection) -> Result<i64> {
    let rows=bounded(sqlx::query_as::<_,(String,String,Option<i32>)>("select starts_at::text,ends_at::text,break_minutes::int from private.profiles_delivery limit $1").bind(LIMIT).fetch_all(db).await?)?;
    let mut total = 0i64;
    for (start, end, pause) in rows {
        let dt = stamp(&end)?
            .as_microsecond()
            .checked_sub(stamp(&start)?.as_microsecond())
            .ok_or(INVALID)?;
        total = total
            .checked_add(dt.div_euclid(60_000_000) - i64::from(pause.unwrap_or_default()))
            .ok_or(INVALID)?;
    }
    Ok(total)
}
pub(super) async fn own(db: &mut PgConnection, _: Empty) -> Result<Value> {
    read(db, false).await
}
pub(super) async fn person(db: &mut PgConnection, q: Person) -> Result<Value> {
    select_person(db, q).await?;
    read(db, true).await
}
async fn read(db: &mut PgConnection, full: bool) -> Result<Value> {
    let observed_at = jiff::Timestamp::now();
    let r=sqlx::query("select id::text,lecturer,moderator,luminovia_user_id::text,display_name,bio_de,bio_en,time_zone,country,teaching_experience,languages,labels from private.profiles_details")
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let minutes = if r.try_get::<bool, _>("lecturer")? {
        Some(minutes(&mut *db).await?)
    } else {
        None
    };
    let mut data = json!({"country":r.try_get::<Option<String>,_>("country")?.unwrap_or_default(),
 "teaching_experience":r.try_get::<Option<String>,_>("teaching_experience")?.unwrap_or_default(),
 "languages":r.try_get::<Option<Vec<String>>,_>("languages")?.unwrap_or_default(),
 "labels":r.try_get::<Option<Vec<String>>,_>("labels")?.unwrap_or_default(),"teaching_minutes":minutes});
    if full {
        for key in [
            "id",
            "luminovia_user_id",
            "display_name",
            "bio_de",
            "bio_en",
            "time_zone",
        ] {
            data[key] = json!(r.try_get::<Option<String>, _>(key)?);
        }
        data["can_moderate"] = json!(r.try_get::<bool, _>("moderator")?);
        let mut topics = Vec::new();
        let rows = sqlx::query(
            "select id::text,label_de,label_en,kind::text,verified,valid_until::text
             from private.profiles_topics order by id limit $1",
        )
        .bind(LIMIT)
        .fetch_all(db)
        .await?;
        for t in bounded(rows)? {
            let current = match t.try_get::<Option<String>, _>("valid_until")?.as_deref() {
                None | Some("infinity") => true,
                Some("-infinity") => false,
                Some(until) => stamp(until)? > observed_at,
            };
            topics.push(json!({
                "id": t.try_get::<String,_>("id")?,
                "label_de": t.try_get::<Option<String>,_>("label_de")?,
                "label_en": t.try_get::<Option<String>,_>("label_en")?,
                "kind": t.try_get::<String,_>("kind")?,
                "verified": t.try_get::<bool,_>("verified")? && current
            }));
        }
        data["topics"] = Value::Array(topics);
    }
    Ok(data)
}
