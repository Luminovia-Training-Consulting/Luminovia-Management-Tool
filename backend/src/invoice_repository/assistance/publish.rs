//! Draft versions, immutable publications and replay-safe management receipts.
use super::*;
fn empty() -> Value {
    json!({})
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_id: Option<String>,
    p_request_id: String,
    p_expected_version: i32,
    p_action: String,
    #[serde(default = "empty")]
    p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    title_de: String,
    title_en: String,
    body_de: String,
    body_en: String,
    important: bool,
    audience_roles: Vec<String>,
    starts_at: String,
    ends_at: String,
    time_zone: String,
}
async fn save(db: &mut PgConnection, key: &str, version: i32, payload: Value) -> Result<()> {
    let mut d: Draft = serde_json::from_value(payload).map_err(|_| BAD)?;
    let roles = &mut d.audience_roles;
    roles.sort();
    if roles.len() > 6
        || roles.windows(2).any(|x| x[0] == x[1])
        || roles.iter().any(|r| {
            !matches!(
                r.as_str(),
                "admin" | "management" | "senior_lecturer" | "lecturer" | "client" | "participant"
            )
        })
    {
        return Err(BAD);
    }
    let starts = d.starts_at.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
    let ends = d.ends_at.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
    if starts >= ends
        || !sqlx::query_scalar::<_, bool>(
            "select exists(select from pg_catalog.pg_timezone_names where name=$1)",
        )
        .bind(&d.time_zone)
        .fetch_one(&mut *db)
        .await?
    {
        return Err(BAD);
    }
    let revision: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::CREATED_ASSIST_EDIT_REVISIONS,
    )
    .bind(key)
    .bind(version)
    .bind(d.title_de.trim_matches(' '))
    .bind(d.title_en.trim_matches(' '))
    .bind(d.body_de.trim_matches(' '))
    .bind(d.body_en.trim_matches(' '))
    .bind(d.important)
    .bind(&*roles)
    .bind(starts.to_string())
    .bind(ends.to_string())
    .bind(d.time_zone)
    .fetch_one(&mut *db)
    .await?;
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ASSIST_EDIT_NOTICES)
        .bind(revision)
        .bind(version)
        .bind(key)
        .execute(db)
        .await?;
    Ok(())
}
async fn publish(
    db: &mut PgConnection,
    key: &str,
    draft: &str,
    version: i32,
    next: i32,
) -> Result<()> {
    let (roles,important,starts,ends,now):(Vec<String>,bool,String,String,String)=sqlx::query_as("select audience_roles,important,starts_at::text,ends_at::text,clock_timestamp()::text from private.assist_revisions where id=$1::text::uuid and announcement_id=$2::text::uuid")
 .bind(draft).bind(key).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let now = crate::invoice_repository::period::stamp(&now)?;
    if roles.iter().any(|x| x == "owner")
        || crate::invoice_repository::period::stamp(&starts)? > now
        || crate::invoice_repository::period::stamp(&ends)? <= now
    {
        return Err(BAD);
    }
    sqlx::query(crate::invoice_repository::business_activity::CREATED_ASSIST_EDIT_PUBLICATIONS)
        .bind(draft)
        .execute(&mut *db)
        .await?;
    let updated =
        sqlx::query(crate::invoice_repository::business_activity::UPDATED_ASSIST_EDIT_NOTICES)
            .bind(draft)
            .bind(key)
            .bind(next)
            .bind(version)
            .execute(&mut *db)
            .await?;
    if updated.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    if important {
        crate::invoice_repository::notification_create::Notice::Broadcast
            .insert(db, draft)
            .await?;
    }
    Ok(())
}

pub(super) async fn manage(db: &mut PgConnection, p: Input) -> Result<Value> {
    if !lock(db).await?.1 {
        return Err(DENIED);
    }
    let token = id(&p.p_request_id)?;
    let target = p.p_id.as_deref().map(id).transpose()?;
    let version = p.p_expected_version;
    let action = p.p_action.as_str();
    if version < 0
        || !matches!(action, "save" | "publish" | "archive" | "recover")
        || !p.p_payload.is_object()
        || action != "save" && p.p_payload != empty()
    {
        return Err(BAD);
    }
    let signature =
        json!({"id":target,"action":action,"version":version,"payload":p.p_payload}).to_string();
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('announcement-request:'||auth.uid()::text||$1,0))").bind(&token).execute(&mut *db).await?;
    let prior:Option<(bool,String)>=sqlx::query_as("select payload=$2::text::jsonb,result::text from private.assist_edit_requests where request_id=$1::text::uuid").bind(&token).bind(&signature).fetch_optional(&mut *db).await?;
    if let Some((matches, raw)) = prior {
        return if matches { decode(&raw) } else { Err(BAD) };
    }
    let (key, archived, draft, current) = if let Some(key) = target {
        let (before,archived,draft,current):(i32,bool,Option<String>,Option<String>)=sqlx::query_as("select version,archived_at is not null,draft_revision_id::text,published_revision_id::text from private.assist_edit_notices where id=$1::text::uuid for update").bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if before != version {
            return Err(ReadError::Conflict);
        }
        (key, archived, draft, current)
    } else {
        if action != "save" || version != 0 {
            return Err(BAD);
        }
        let key: String = sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_ASSIST_EDIT_NOTICES,
        )
        .fetch_one(&mut *db)
        .await?;
        (key, false, None, None)
    };
    let next = version.checked_add(1).ok_or(ReadError::TooLarge)?;
    let event = match action {
        "save" if !archived => {
            save(db, &key, next, p.p_payload).await?;
            "announcement.draft_saved"
        }
        "publish" if !archived && draft != current => {
            publish(db, &key, draft.as_deref().ok_or(BAD)?, version, next).await?;
            "announcement.published"
        }
        "archive" if !archived => {
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ASSIST_EDIT_NOTICES_2).bind(&key).bind(next).execute(&mut *db).await?;
            "announcement.archived"
        }
        "recover" if archived => {
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ASSIST_EDIT_NOTICES_3).bind(&key).bind(next).execute(&mut *db).await?;
            "announcement.recovered"
        }
        _ => return Err(BAD),
    };
    audit(db, event, &key).await?;
    let result = bulletins::record(db, &key).await?;
    sqlx::query("insert into private.assist_edit_requests(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::jsonb)").bind(token).bind(signature).bind(result.to_string()).execute(db).await?;
    Ok(result)
}
