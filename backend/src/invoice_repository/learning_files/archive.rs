use super::*;
fn size() -> i64 {
    30
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct List {
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "size")]
    p_limit: i64,
}
pub(super) async fn list(db: &mut PgConnection, p: List) -> Result<Value> {
    let c = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 50)?;
    let rows=sqlx::query("select d.id::text,d.original_name,d.deleted_at::text from private.learning_file_personal d
        where d.deleted_at is not null and ($1::text is null or (d.deleted_at,d.id)<($1::text::timestamptz,$2::text::uuid))
        order by d.deleted_at desc,d.id desc limit $3").bind(c.at).bind(c.key).bind(c.limit).fetch_all(db).await?;
    let mut items = Vec::new();
    for r in rows {
        items.push(json!({"id":text(&r,"id")?,"original_name":text(&r,"original_name")?,"archived_at":instant(text(&r,"deleted_at")?)?}));
    }
    Ok(Value::Array(items))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Restore {
    p_id: String,
}
pub(super) async fn restore(db: &mut PgConnection, p: Restore) -> Result<Value> {
    let key = id(&p.p_id)?;
    setting(db, "document", &key).await?;
    for lock in ["permanent-deletion", "portal-user-activation"] {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(lock)
            .execute(&mut *db)
            .await?;
    }
    require(
        db,
        "select id from private.material_restore_actor for share",
    )
    .await?;
    let archived: bool = sqlx::query_scalar(
        "select deleted_at is not null from private.material_restore_file for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if archived {
        let change = sqlx::query(
            "update private.material_restore_file set deleted_at=null where deleted_at is not null",
        )
        .execute(&mut *db)
        .await?;
        if change.rows_affected() != 1 {
            return Err(STALE);
        }
    }
    require(
        db,
        "select id from private.material_restore_file where deleted_at is null",
    )
    .await?;
    if archived {
        audit(db,"insert into private.material_restore_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)","document.restored",&key,json!({})).await?;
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
        "select id from private.material_inspect_actor for share",
        "select role from private.material_inspect_role for share",
        "select id from private.material_inspect_company for share",
        "select id from private.material_inspect_run for share",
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
    let rows=sqlx::query("select kind,id::text,version_id::text,version,original_name,audience,withdrawn from private.learning_file_retained f
        where $1::text is null or (f.kind,f.id)>($1,$2::text::uuid) order by f.kind,f.id limit 51")
        .bind(p.p_after_kind).bind(p.p_after_id.as_deref().map(id).transpose()?).fetch_all(&mut *db).await?;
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
    audit(db,"insert into private.material_inspect_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
        "course.retained_files_inspected",&run,json!({"organisation_id":org,"purpose":reason,"returned_count":items.len()})).await?;
    Ok(json!({"items":items,"next_cursor":next}))
}
