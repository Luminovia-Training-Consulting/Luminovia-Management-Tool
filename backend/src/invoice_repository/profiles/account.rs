use super::*;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveAccountProfileInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_payload: Value,
}
pub(super) async fn get(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (operational, raw, email): (bool, String, Option<String>) =
        crate::invoice_repository::projection_dao::profiles_account()
            .record_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let mut profile: Value = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    profile["email"] = json!(email);
    let (roles, permissions) = if operational {
        let roles: Vec<String> = crate::invoice_repository::projection_dao::reader_roles()
            .scalar_all(&mut *db)
            .await?;
        let permissions = dao::permissions(db).await?;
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
    let row = dao::account(db).await?;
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
        || !crate::invoice_repository::period::known_zone(&zone)
    {
        return Err(BAD);
    }
    crate::invoice_repository::period::arm_stored_zone(db, &zone).await?;
    let result = dao::save(
        db,
        dao::Account {
            name,
            de,
            en,
            phone,
            zone,
            locale,
        },
    )
    .await?;
    if result.rows_affected() != 1 {
        return Err(DENIED);
    }
    get(db, Empty {}).await
}
