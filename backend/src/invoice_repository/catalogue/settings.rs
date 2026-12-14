//! Each account has independent dashboard and sharing versions. UI patches
//! merge under the same row lock as locale changes, including the first save.
use super::{account::Empty, *};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Patch {
    p_patch: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    p_expected_version: i32,
    p_payload: Value,
}
fn next(version: i32) -> Result<i32> {
    if version < 0 {
        return Err(BAD);
    }
    version.checked_add(1).ok_or(STALE)
}
pub(super) async fn personal(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let r =
        sqlx::query("select locale,theme,sidebar_collapsed,version from private.account_personal")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    Ok(
        json!({"language":text(&r,"locale")?,"theme":r.try_get::<Option<&str>,_>("theme")?.unwrap_or("system"),
 "sidebar_collapsed":r.try_get::<Option<bool>,_>("sidebar_collapsed")?.unwrap_or(false),
 "version":r.try_get::<Option<i32>,_>("version")?.unwrap_or(0)}),
    )
}
pub(super) async fn patch(db: &mut PgConnection, p: Patch) -> Result<Value> {
    let v = &p.p_patch;
    fields(v, &["language", "theme", "sidebar_collapsed"])?;
    if v == &json!({})
        || v.get("language")
            .is_some_and(|s| !matches!(s.as_str(), Some("de" | "en")))
        || v.get("theme")
            .is_some_and(|s| !matches!(s.as_str(), Some("system" | "light" | "dark")))
        || v.get("sidebar_collapsed").is_some_and(|s| !s.is_boolean())
    {
        return Err(BAD);
    }
    sqlx::query("select id from private.settings_profile for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query(
        "insert into private.settings_ui(user_id) values(auth.uid()) on conflict do nothing",
    )
    .execute(&mut *db)
    .await?;
    let row =
        sqlx::query("select theme,sidebar_collapsed,version from private.settings_ui for update")
            .fetch_one(&mut *db)
            .await?;
    let theme = v["theme"].as_str().unwrap_or(text(&row, "theme")?);
    let collapsed = v["sidebar_collapsed"]
        .as_bool()
        .unwrap_or(flag(&row, "sidebar_collapsed")?);
    let version = next(row.try_get("version")?)?;
    sqlx::query("update private.settings_ui set theme=$1,sidebar_collapsed=$2,version=$3,updated_at=$4::text::timestamptz where user_id=auth.uid() returning version")
 .bind(theme).bind(collapsed).bind(version).bind(utc(Timestamp::now())).fetch_one(&mut *db).await?;
    if let Some(locale) = v["language"].as_str() {
        sqlx::query(
            "update private.settings_profile set locale=$1 where id=auth.uid() returning id",
        )
        .bind(locale)
        .fetch_one(&mut *db)
        .await?;
    }
    personal(db, Empty {}).await
}
const WIDGETS: [&str; 5] = [
    "teaching_day",
    "activity",
    "contracts",
    "files",
    "followups",
];
pub(super) async fn widgets(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let Some(r) =
        sqlx::query("select widget_order,hidden_widgets,version from private.account_dashboard")
            .fetch_optional(db)
            .await?
    else {
        return Ok(json!({"widget_order":WIDGETS,"hidden_widgets":[],"version":0}));
    };
    Ok(
        json!({"widget_order":r.try_get::<Vec<String>,_>("widget_order")?,"hidden_widgets":r.try_get::<Vec<String>,_>("hidden_widgets")?,"version":r.try_get::<i32,_>("version")?}),
    )
}
fn widget_set(v: &Value) -> Result<Vec<&str>> {
    let list = v.as_array().ok_or(BAD)?;
    if list.len() > WIDGETS.len() {
        return Err(BAD);
    }
    let mut keys = Vec::with_capacity(list.len());
    for item in list {
        let key = item.as_str().ok_or(BAD)?;
        if !WIDGETS.contains(&key) || keys.contains(&key) {
            return Err(BAD);
        }
        keys.push(key);
    }
    Ok(keys)
}
pub(super) async fn save_widgets(db: &mut PgConnection, p: Edit) -> Result<Value> {
    let v = &p.p_payload;
    fields(v, &["widget_order", "hidden_widgets"])?;
    let order = widget_set(&v["widget_order"])?;
    let hidden = widget_set(&v["hidden_widgets"])?;
    if order.len() != WIDGETS.len() {
        return Err(BAD);
    }
    let version = next(p.p_expected_version)?;
    sqlx::query(
        "insert into private.settings_widgets(user_id) values(auth.uid()) on conflict do nothing",
    )
    .execute(&mut *db)
    .await?;
    sqlx::query("update private.settings_widgets set widget_order=$1,hidden_widgets=$2,version=$3,updated_at=$4::text::timestamptz
 where user_id=auth.uid() and version=$5 returning version").bind(&order).bind(&hidden).bind(version).bind(utc(Timestamp::now())).bind(p.p_expected_version)
 .fetch_optional(db).await?.ok_or(STALE)?;
    Ok(json!({"widget_order":order,"hidden_widgets":hidden,"version":version}))
}
pub(super) async fn visibility(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let r=sqlx::query("select phone,email,version,phone_visible,email_visible,staff from private.account_contacts").fetch_optional(db).await?.ok_or(DENIED)?;
    let field = |k: &str| -> Result<Option<&str>> {
        Ok(r.try_get::<Option<&str>, _>(k)?.filter(|s| !s.is_empty()))
    };
    Ok(
        json!({"email_address":field("email")?,"phone_number":field("phone")?,"can_share":flag(&r,"staff")?,
 "phone_visible":r.try_get::<Option<bool>,_>("phone_visible")?.unwrap_or(false),"email_visible":r.try_get::<Option<bool>,_>("email_visible")?.unwrap_or(false),
 "version":r.try_get::<Option<i32>,_>("version")?.unwrap_or_default()}),
    )
}
pub(super) async fn save_visibility(db: &mut PgConnection, p: Edit) -> Result<Value> {
    let v = &p.p_payload;
    fields(v, &["email_visible", "phone_visible"])?;
    let email = v["email_visible"].as_bool().ok_or(BAD)?;
    let phone = v["phone_visible"].as_bool().ok_or(BAD)?;
    let version = next(p.p_expected_version)?;
    if (email || phone) && visibility(db, Empty {}).await?["can_share"] != true {
        return Err(DENIED);
    }
    sqlx::query(
        "insert into private.settings_contacts(user_id) values(auth.uid()) on conflict do nothing",
    )
    .execute(&mut *db)
    .await?;
    sqlx::query("update private.settings_contacts set email_visible=$1,phone_visible=$2,version=$3,updated_at=$4::text::timestamptz
 where user_id=auth.uid() and version=$5 returning version").bind(email).bind(phone).bind(version).bind(utc(Timestamp::now())).bind(p.p_expected_version)
 .fetch_optional(&mut *db).await?.ok_or(STALE)?;
    visibility(db, Empty {}).await
}
