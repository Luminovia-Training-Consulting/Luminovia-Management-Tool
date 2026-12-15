//! Favourites are references, never a grant on the destination. The read
//! projection resolves labels against today's visible organisations and topics.
use super::*;
use crate::{identifiers::parse_uuid_bytes, invoice_repository::records::instant};

const LIMIT: usize = 200;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    #[serde(default)]
    p_search: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_kind: String,
    p_id: String,
    p_enabled: bool,
}

pub(super) async fn read(db: &mut PgConnection, p: Search) -> Result<Value> {
    if p.p_search.chars().count() > 100 || p.p_search.contains('\0') {
        return Err(BAD);
    }
    if sqlx::query("select id from private.favourite_actor")
        .fetch_optional(&mut *db)
        .await?
        .is_none()
    {
        return Err(DENIED);
    }
    let rows=sqlx::query_as::<_,(String,String,String,String)>(
        "select f.kind,f.resource_id::text,t.label,f.created_at::text from private.favourite_items f
         join private.favourite_targets t on t.kind=f.kind and t.id=f.resource_id
         order by f.created_at desc,f.resource_id,f.kind limit $1")
        .bind(LIMIT as i64+1).fetch_all(&mut *db).await?;
    if rows.len() > LIMIT {
        return Err(ReadError::TooLarge);
    }
    let mut items = Vec::with_capacity(rows.len());
    for (kind, id, label, created) in rows {
        items.push(json!({"kind":kind,"id":id,"label":label,"created_at":instant(&created)?}));
    }
    // Literal substring semantics: '%' and '_' are not wildcards.
    let folded = crate::invoice_repository::text_case::Case::term(db, &p.p_search).await?;
    let organisations = sqlx::query_as::<_, (String, String)>(
        "select id::text,name from private.favourite_organisations
         where strpos(lower(name),$1)>0 order by name,id limit 100",
    )
    .bind(folded)
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(id, label)| json!({"id":id,"label":label}))
    .collect::<Vec<_>>();
    Ok(json!({"items":items,"organisations":organisations}))
}

pub(super) async fn write(db: &mut PgConnection, p: Change) -> Result<Value> {
    if !matches!(p.p_kind.as_str(), "topic" | "organisation") {
        return Err(BAD);
    }
    parse_uuid_bytes(&p.p_id).map_err(|_| BAD)?;
    let id = p.p_id.to_ascii_lowercase();
    let actor: String =
        sqlx::query_scalar("select id::text from private.favourite_write_profile for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("favourites:{actor}"))
        .execute(&mut *db)
        .await?;
    if !p.p_enabled {
        sqlx::query("delete from private.favourite_write_remove where kind=$1 and resource_id=$2::text::uuid")
            .bind(p.p_kind).bind(id).execute(db).await?;
        return Ok(Value::Bool(false));
    }
    if sqlx::query("select id from private.favourite_targets where kind=$1 and id=$2::text::uuid")
        .bind(&p.p_kind)
        .bind(&id)
        .fetch_optional(&mut *db)
        .await?
        .is_none()
    {
        return Err(DENIED);
    }
    // Hidden destinations still count towards the original account limit.
    let existing = sqlx::query_as::<_, (String, String)>(
        "select kind,resource_id::text from private.favourite_items limit $1",
    )
    .bind(LIMIT as i64 + 1)
    .fetch_all(&mut *db)
    .await?;
    if existing
        .iter()
        .any(|(kind, key)| *kind == p.p_kind && *key == id)
    {
        return Ok(Value::Bool(true));
    }
    if existing.len() >= LIMIT {
        return Err(ReadError::TooLarge);
    }
    sqlx::query(
        "insert into private.favourite_write_add(user_id,kind,resource_id)
        values(auth.uid(),$1,$2::text::uuid) on conflict do nothing",
    )
    .bind(p.p_kind)
    .bind(id)
    .execute(db)
    .await?;
    Ok(Value::Bool(true))
}
