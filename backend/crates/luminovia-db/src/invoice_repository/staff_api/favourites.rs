//! Favourites are references, never a grant on the destination. The read
//! projection resolves labels against today's visible organisations and topics.
mod dao;
use super::*;
use crate::invoice_repository::records::instant;
use luminovia_domain::identifiers::parse_uuid_bytes;

const LIMIT: usize = 200;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "MyFavouritesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetFavouriteInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    p_kind: String,
    p_id: String,
    p_enabled: bool,
}

pub(super) async fn read(db: &mut PgConnection, p: Search) -> Result<Value> {
    if p.p_search.chars().count() > 100 || p.p_search.contains('\0') {
        return Err(BAD);
    }
    if crate::invoice_repository::row_dao::favourite_actor()
        .optional(&mut *db)
        .await?
        .is_none()
    {
        return Err(DENIED);
    }
    let rows = dao::items(db).await?;
    if rows.len() > LIMIT {
        return Err(ReadError::TooLarge);
    }
    let mut items = Vec::with_capacity(rows.len());
    for (kind, id, label, created) in rows {
        items.push(json!({"kind":kind,"id":id,"label":label,"created_at":instant(&created)?}));
    }
    // Literal substring semantics: '%' and '_' are not wildcards.
    let folded = crate::invoice_repository::text_case::Case::term(db, &p.p_search).await?;
    let organisations = dao::organisations(db, folded)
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
    let actor: String = crate::invoice_repository::projection_dao::favourite_write_profile()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::context_dao::Lock::key(format!("favourites:{actor}"))
        .acquire(&mut *db)
        .await?;
    if !p.p_enabled {
        crate::invoice_repository::mutation_dao::delete_favourite_write_remove(db, p.p_kind, id)
            .await?;
        return Ok(Value::Bool(false));
    }
    if !dao::visible(db, &p.p_kind, &id).await? {
        return Err(DENIED);
    }
    // Hidden destinations still count towards the original account limit.
    let existing = dao::keys(db).await?;
    if existing
        .iter()
        .any(|(kind, key)| *kind == p.p_kind && *key == id)
    {
        return Ok(Value::Bool(true));
    }
    if existing.len() >= LIMIT {
        return Err(ReadError::TooLarge);
    }
    dao::insert(db, p.p_kind, &id).await?;
    Ok(Value::Bool(true))
}
