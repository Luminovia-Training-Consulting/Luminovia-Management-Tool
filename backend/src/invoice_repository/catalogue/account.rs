//! Own-account controls. An avatar points to an exact scanned version. No
//! upload operation or new revision can silently change the displayed image.
use super::*;
use crate::invoice_repository::records::instant;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Name {
    p_display_name: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Choice {
    p_expected_version: i32,
    p_visible: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Person {
    p_user_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Version {
    p_version_id: Option<String>,
}
async fn lock(db: &mut PgConnection) -> Result<String> {
    sqlx::query_scalar("select id::text from private.account_write_actor for update")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn authenticator(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (mode, privileged): (String, bool) =
        sqlx::query_as("select mode,privileged from private.account_options")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    Ok(json!(
        privileged && matches!(mode.as_str(), "enrolment" | "required")
    ))
}
pub(super) async fn name(db: &mut PgConnection, p: Name) -> Result<Value> {
    let name = p.p_display_name.trim();
    if name.is_empty() || name.contains('\0') || name.chars().count() > 120 {
        return Err(BAD);
    }
    let saved: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACCOUNT_WRITE_NAME,
    )
    .bind(name)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    Ok(Value::String(saved))
}
pub(super) async fn topics(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (staff, visible, version): (bool, Option<bool>, Option<i32>) =
        sqlx::query_as("select staff,topics_visible,topics_version from private.account_options")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    Ok(json!({"can_share":staff,"visible":visible.unwrap_or(true),"version":version.unwrap_or(0)}))
}
pub(super) async fn set_topics(db: &mut PgConnection, p: Choice) -> Result<Value> {
    if p.p_expected_version < 0 {
        return Err(BAD);
    }
    lock(db).await?;
    let next = p.p_expected_version.checked_add(1).ok_or(BAD)?;
    if p.p_visible && topics(db, Empty {}).await?["can_share"] != true {
        return Err(DENIED);
    }
    sqlx::query("insert into private.account_write_topics(user_id) values(auth.uid()) on conflict do nothing").execute(&mut *db).await?;
    let action_at = jiff::Timestamp::now().to_string();
    sqlx::query("update private.account_write_topics set topics_visible=$1,topics_version=$2,updated_at=$4::text::timestamptz where user_id=auth.uid() and topics_version=$3 returning topics_version")
 .bind(p.p_visible).bind(next).bind(p.p_expected_version).bind(&action_at).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    topics(db, Empty {}).await
}
fn png(row: &PgRow) -> Result<bool> {
    Ok(text(row, "mime_type")? == "image/png"
        && (1..=2_097_152).contains(&row.try_get::<i64, _>("size_bytes")?))
}
pub(super) async fn avatar(db: &mut PgConnection, p: Person) -> Result<Value> {
    let r=sqlx::query("select version_id::text,updated_at::text,mime_type,size_bytes from private.account_pictures where id=$1::text::uuid").bind(id(&p.p_user_id)?).fetch_optional(db).await?.ok_or(DENIED)?;
    if let Some(key) = r.try_get::<Option<&str>, _>("version_id")?
        && png(&r)?
    {
        return Ok(json!({"version_id":key,"updated_at":instant(text(&r,"updated_at")?)?}));
    }
    Ok(Value::Null)
}
pub(super) async fn set_avatar(db: &mut PgConnection, p: Version) -> Result<Value> {
    let target = p.p_version_id.as_deref().map(id).transpose()?;
    let owner = lock(db).await?;
    let previous:Option<String>=sqlx::query_scalar("select document_version_id::text from private.account_write_avatar where user_id=auth.uid() for update").fetch_optional(&mut *db).await?;
    if let Some(key) = &target {
        let row=sqlx::query("select v.mime_type,v.size_bytes from private.account_write_doc d join private.account_write_png v on v.document_id=d.id where v.id=$1::text::uuid for share of d,v")
 .bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if !png(&row)? {
            return Err(DENIED);
        }
    }
    if target != previous {
        let action = if let Some(key) = &target {
            if previous.is_none() {
                sqlx::query("insert into private.account_write_avatar(user_id,document_version_id) values(auth.uid(),$1::text::uuid)").bind(key).execute(&mut *db).await?;
            } else {
                let action_at = jiff::Timestamp::now().to_string();
                sqlx::query("update private.account_write_avatar set document_version_id=$1::text::uuid,updated_at=$2::text::timestamptz where user_id=auth.uid() returning user_id").bind(key).bind(&action_at).fetch_optional(&mut *db).await?.ok_or(STALE)?;
            }
            "profile.avatar_selected"
        } else {
            sqlx::query("delete from private.account_write_avatar where user_id=auth.uid() returning user_id").fetch_optional(&mut *db).await?.ok_or(STALE)?;
            "profile.avatar_removed"
        };
        sqlx::query(crate::admin_activity::ACCOUNT_WRITE_AUDIT)
            .bind(action)
            .bind(json!({"version_id":target}).to_string())
            .execute(&mut *db)
            .await?;
    }
    avatar(db, Person { p_user_id: owner }).await
}
