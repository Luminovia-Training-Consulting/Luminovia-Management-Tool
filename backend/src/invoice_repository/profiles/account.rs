use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_payload: Value,
}
pub(super) async fn get(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (operational, raw, email): (bool, String, Option<String>) =
        sqlx::query_as("select operational,profile::text,email from private.profiles_account")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let mut profile: Value = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    profile["email"] = json!(email);
    let (roles, permissions) = if operational {
        let roles: Vec<String> =
            sqlx::query_scalar("select role::text from private.reader_roles order by role")
                .fetch_all(&mut *db)
                .await?;
        let permissions: Vec<String> = sqlx::query_scalar(
            "select distinct permission::text from private.reader_grants order by 1",
        )
        .fetch_all(db)
        .await?;
        (roles, permissions)
    } else {
        (vec![String::from("guest")], vec![])
    };
    Ok(json!({"profile":profile,"roles":roles,"permissions":permissions}))
}
pub(super) async fn save(db: &mut PgConnection, q: Save) -> Result<Value> {
    let fields = q.p_payload.as_object().ok_or(BAD)?;
    for (k, v) in fields {
        if !matches!(
            k.as_str(),
            "display_name" | "bio_de" | "bio_en" | "phone" | "time_zone" | "locale"
        ) || !(v.is_string() || (k == "phone" && v.is_null()))
        {
            return Err(BAD);
        }
    }
    let row=sqlx::query("select display_name,bio_de,bio_en,phone,time_zone,locale::text from private.profiles_write_account where id=auth.uid() for update")
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let field = |key: &str| -> Result<Option<String>> {
        match fields.get(key) {
            Some(v) => Ok(v.as_str().map(str::to_owned)),
            None => Ok(row.try_get(key)?),
        }
    };
    let name = field("display_name")?.ok_or(BAD)?;
    let name = name.trim_matches(' ');
    let de = field("bio_de")?;
    let en = field("bio_en")?;
    let phone = field("phone")?;
    let zone = field("time_zone")?.ok_or(BAD)?;
    let locale = field("locale")?.ok_or(BAD)?;
    if !(1..=120).contains(&name.chars().count())
        || [&de, &en]
            .iter()
            .any(|s| s.as_deref().is_some_and(|s| s.chars().count() > 4000))
        || phone.as_deref().is_some_and(|s| s.chars().count() > 50)
        || !matches!(locale.as_str(), "de" | "en")
    {
        return Err(BAD);
    }
    sqlx::query("select name from pg_catalog.pg_timezone_names where name=$1")
        .bind(&zone)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let result = sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_PROFILES_WRITE_ACCOUNT,
    )
    .bind(name)
    .bind(de)
    .bind(en)
    .bind(phone)
    .bind(zone)
    .bind(locale)
    .execute(&mut *db)
    .await?;
    if result.rows_affected() != 1 {
        return Err(DENIED);
    }
    get(db, Empty {}).await
}
