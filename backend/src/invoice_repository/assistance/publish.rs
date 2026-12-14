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
    let revision:String=sqlx::query_scalar("insert into private.assist_edit_revisions(announcement_id,revision,title_de,title_en,body_de,body_en,important,audience_roles,starts_at,ends_at,time_zone,created_by)
 values($1::text::uuid,$2,$3,$4,$5,$6,$7,$8,$9::text::timestamptz,$10::text::timestamptz,$11,auth.uid()) returning id::text")
 .bind(key).bind(version).bind(d.title_de.trim_matches(' ')).bind(d.title_en.trim_matches(' ')).bind(d.body_de.trim_matches(' ')).bind(d.body_en.trim_matches(' ')).bind(d.important).bind(&*roles).bind(starts.to_string()).bind(ends.to_string()).bind(d.time_zone).fetch_one(&mut *db).await?;
    sqlx::query("update private.assist_edit_notices set draft_revision_id=$1::text::uuid,version=$2,updated_at=clock_timestamp() where id=$3::text::uuid").bind(revision).bind(version).bind(key).execute(db).await?;
    Ok(())
}
async fn publish(db: &mut PgConnection, key: &str, draft: &str) -> Result<()> {
    let (roles,important,starts,ends,now):(Vec<String>,bool,String,String,String)=sqlx::query_as("select audience_roles,important,starts_at::text,ends_at::text,clock_timestamp()::text from private.assist_revisions where id=$1::text::uuid and announcement_id=$2::text::uuid")
 .bind(draft).bind(key).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let now = crate::invoice_repository::period::stamp(&now)?;
    if roles.iter().any(|x| x == "owner")
        || crate::invoice_repository::period::stamp(&starts)? > now
        || crate::invoice_repository::period::stamp(&ends)? <= now
    {
        return Err(BAD);
    }
    sqlx::query("insert into private.assist_edit_publications(revision_id,published_by) values($1::text::uuid,auth.uid())").bind(draft).execute(&mut *db).await?;
    sqlx::query("update private.assist_edit_notices set published_revision_id=$1::text::uuid,version=version+1,updated_at=clock_timestamp() where id=$2::text::uuid").bind(draft).bind(key).execute(&mut *db).await?;
    if important {
        sqlx::query("insert into private.assist_edit_notifications(user_id,kind,resource_id) select id,'portal_announcement',revision_id from private.assist_recipients where revision_id=$1::text::uuid on conflict do nothing").bind(draft).execute(db).await?;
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
        let key:String=sqlx::query_scalar("insert into private.assist_edit_notices(created_by) values(auth.uid()) returning id::text").fetch_one(&mut *db).await?;
        (key, false, None, None)
    };
    let next = version.checked_add(1).ok_or(ReadError::TooLarge)?;
    let event = match action {
        "save" if !archived => {
            save(db, &key, next, p.p_payload).await?;
            "announcement.draft_saved"
        }
        "publish" if !archived && draft != current => {
            publish(db, &key, draft.as_deref().ok_or(BAD)?).await?;
            "announcement.published"
        }
        "archive" if !archived => {
            sqlx::query("update private.assist_edit_notices set archived_at=clock_timestamp(),updated_at=clock_timestamp(),version=$2 where id=$1::text::uuid").bind(&key).bind(next).execute(&mut *db).await?;
            "announcement.archived"
        }
        "recover" if archived => {
            sqlx::query("update private.assist_edit_notices set archived_at=null,updated_at=clock_timestamp(),version=$2 where id=$1::text::uuid").bind(&key).bind(next).execute(&mut *db).await?;
            "announcement.recovered"
        }
        _ => return Err(BAD),
    };
    audit(db, event, &key).await?;
    let result = bulletins::record(db, &key).await?;
    sqlx::query("insert into private.assist_edit_requests(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::jsonb)").bind(token).bind(signature).bind(result.to_string()).execute(db).await?;
    Ok(result)
}
