use super::*;
fn size() -> i64 {
    30
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ArchivedPersonalMaterialsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct List {
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "size")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
pub(super) async fn list(db: &mut PgConnection, p: List) -> Result<Value> {
    let c = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 50)?;
    let rows = dao::archived(db, c).await?;
    let mut items = Vec::new();
    for r in rows {
        items.push(json!({"id":text(&r,"id")?,"original_name":text(&r,"original_name")?,"archived_at":instant(text(&r,"deleted_at")?)?}));
    }
    Ok(Value::Array(items))
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RestorePersonalMaterialInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Restore {
    p_id: String,
}
pub(super) async fn restore(db: &mut PgConnection, p: Restore) -> Result<Value> {
    let key = id(&p.p_id)?;
    setting(db, "document", &key).await?;
    for lock in ["permanent-deletion", "portal-user-activation"] {
        crate::invoice_repository::context_dao::Lock::key(lock)
            .acquire(&mut *db)
            .await?;
    }
    require(
        db,
        crate::invoice_repository::row_dao::material_restore_actor(),
    )
    .await?;
    let archived: bool = crate::invoice_repository::projection_dao::material_restore_file()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if archived && super::write_dao::restore(db).await? != 1 {
        return Err(STALE);
    }
    require(
        db,
        crate::invoice_repository::row_dao::material_restore_file_deleted_at(),
    )
    .await?;
    if archived {
        audit(
            db,
            crate::invoice_repository::journal_dao::MATERIAL_RESTORE_AUDIT,
            "document.restored",
            &key,
            json!({}),
        )
        .await?;
    }
    Ok(Value::Null)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspect {
    p_organisation_id: String,
    p_run_id: String,
    p_reason: String,
    p_after_kind: Option<String>,
    p_after_id: Option<String>,
}
pub(super) async fn inspect(db: &mut PgConnection, p: Inspect) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let org = id(&p.p_organisation_id)?;
    setting(db, "org", &org).await?;
    setting(db, "run", &run).await?;
    for sql in [
        crate::invoice_repository::row_dao::material_inspect_actor(),
        crate::invoice_repository::row_dao::material_inspect_role(),
        crate::invoice_repository::row_dao::material_inspect_company(),
        crate::invoice_repository::row_dao::material_inspect_run(),
    ] {
        require(db, sql).await?;
    }
    let reason = p.p_reason.trim_matches(' ');
    if !(8..=300).contains(&reason.chars().count())
        || reason.contains('\0')
        || p.p_after_kind.is_some() != p.p_after_id.is_some()
        || !matches!(p.p_after_kind.as_deref(), None | Some("material" | "exam"))
    {
        return Err(BAD);
    }
    let rows = dao::retained(
        db,
        p.p_after_kind,
        p.p_after_id.as_deref().map(id).transpose()?,
    )
    .await?;
    let mut items = Vec::new();
    for r in rows.iter().take(50) {
        items.push(json!({"file_kind":text(r,"kind")?,"id":text(r,"id")?,"version_id":text(r,"version_id")?,
            "version":r.try_get::<i32,_>("version")?,"name":text(r,"original_name")?,"audience":text(r,"audience")?,"withdrawn":flag(r,"withdrawn")?}));
    }
    let next = if rows.len() > 50 {
        json!({"file_kind":items[49]["file_kind"],"id":items[49]["id"]})
    } else {
        Value::Null
    };
    audit(
        db,
        crate::invoice_repository::journal_dao::MATERIAL_INSPECT_AUDIT,
        "course.retained_files_inspected",
        &run,
        json!({"organisation_id":org,"purpose":reason,"returned_count":items.len()}),
    )
    .await?;
    Ok(json!({"items":items,"next_cursor":next}))
}
