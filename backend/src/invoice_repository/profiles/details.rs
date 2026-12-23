use super::*;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveProfileDetailsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_payload: Details,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ProfileDetailsPayload"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Details {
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
    dao::details(
        db,
        dao::Details {
            country: country.trim_matches(' '),
            languages,
            experience,
            labels,
        },
    )
    .await?;
    crate::invoice_repository::journal_dao::profiles_write_audit(db).await?;
    Ok(Value::Null)
}
async fn minutes(db: &mut PgConnection) -> Result<i64> {
    let rows = bounded(
        crate::invoice_repository::projection_dao::profiles_delivery_bounded()
            .record_all::<(String, String, Option<i32>)>(db)
            .await?,
    )?;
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
    let r = crate::invoice_repository::projection_dao::profiles_details()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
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
        let rows = crate::invoice_repository::projection_dao::profiles_topics_bounded()
            .row_all(db)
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
        data["cv"] = match (
            r.try_get::<Option<String>, _>("cv_id")?,
            r.try_get::<Option<String>, _>("cv_version_id")?,
            r.try_get::<Option<String>, _>("cv_name")?,
        ) {
            (Some(id), Some(current_version_id), Some(name)) => {
                json!({ "id": id, "current_version_id": current_version_id, "name": name })
            }
            _ => Value::Null,
        };
        let (cert_sql, cert_args) = crate::invoice_repository::builder::statement(
            sea_query::Query::select()
                .expr_as(crate::invoice_repository::builder::text("id"), "id")
                .expr_as(
                    crate::invoice_repository::builder::text("current_version_id"),
                    "current_version_id",
                )
                .column("original_name")
                .column("status")
                .from(("private", "profiles_certificates"))
                .order_by("created_at", sea_query::Order::Desc)
                .order_by("id", sea_query::Order::Desc)
                .limit(50),
        );
        let cert_rows = sqlx::query_with(cert_sql, cert_args)
            .fetch_all(&mut *db)
            .await?;
        let mut certificates = Vec::with_capacity(cert_rows.len());
        for cert in cert_rows {
            certificates.push(json!({
                "id": cert.try_get::<String, _>("id")?,
                "current_version_id": cert.try_get::<String, _>("current_version_id")?,
                "name": cert.try_get::<String, _>("original_name")?,
                "status": cert.try_get::<String, _>("status")?,
            }));
        }
        data["certificates"] = Value::Array(certificates);
    }
    Ok(data)
}
