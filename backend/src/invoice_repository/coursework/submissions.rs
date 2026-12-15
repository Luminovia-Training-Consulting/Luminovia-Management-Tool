use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
    p_run_id: String,
    p_after: Option<String>,
}
pub(super) async fn read(db: &mut PgConnection, p: Read) -> Result<Value> {
    let s = Scope::load(db, &p.p_run_id, false).await?;
    let manage = s.writable && (s.manager || s.client);
    let enabled = s.writable && s.intake;
    let upload = enabled && s.learner && s.enrolled;
    let key = p.p_after.as_deref().map(id).transpose()?;
    let before = if let Some(k) = &key {
        Some(
            sqlx::query_scalar::<_, String>(
                "select created_at::text from private.coursework_cursor where id=$1::text::uuid",
            )
            .bind(k)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?,
        )
    } else {
        None
    };
    let rows=sqlx::query("select id::text,original_name,size_bytes::bigint,created_at::text,participant,own from private.coursework_files f
        where status='clean' and ($1::text is null or (f.created_at,f.id)<($1::text::timestamptz,$2::text::uuid))
        order by f.created_at desc,f.id desc limit 51").bind(before).bind(key).fetch_all(db).await?;
    let mut entries = Vec::new();
    for r in rows.iter().take(50) {
        entries.push(json!({"version_id":text(r,"id")?,"name":text(r,"original_name")?,"size_bytes":r.try_get::<i64,_>("size_bytes")?,
            "submitted_at":instant(text(r,"created_at")?)?,"participant":optional(r,"participant")?,"can_withdraw":manage||(upload&&flag(r,"own")?)}));
    }
    let next = if rows.len() > 50 {
        Some(text(&rows[49], "id")?)
    } else {
        None
    };
    Ok(
        json!({"enabled":enabled,"can_manage":manage,"can_upload":upload,"entries":entries,"next":next}),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    p_run_id: String,
    p_enabled: bool,
}
pub(super) async fn set(db: &mut PgConnection, p: Settings) -> Result<Value> {
    let s = Scope::load(db, &p.p_run_id, true).await?;
    if !(s.manager || s.client) {
        return Err(DENIED);
    }
    let change = sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_CW_SETTINGS_INTAKE,
    )
    .bind(p.p_enabled)
    .execute(&mut *db)
    .await?;
    if change.rows_affected() == 0 {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_CW_SETTINGS_INTAKE)
            .bind(&s.run)
            .bind(p.p_enabled)
            .execute(&mut *db)
            .await?;
    }
    audit(
        db,
        if p.p_enabled {
            "course_submissions.enabled"
        } else {
            "course_submissions.disabled"
        },
        &s.run,
        None,
    )
    .await?;
    Ok(json!(p.p_enabled))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Withdraw {
    p_run_id: String,
    p_version_id: String,
}
pub(super) async fn withdraw(db: &mut PgConnection, p: Withdraw) -> Result<Value> {
    let s = Scope::load(db, &p.p_run_id, true).await?;
    let key = id(&p.p_version_id)?;
    setting(db, "file", &key).await?;
    if !s.manager {
        if s.client {
            let owner: String =
                sqlx::query_scalar("select uploaded_by::text from private.cw_remove_uploader")
                    .fetch_optional(&mut *db)
                    .await?
                    .ok_or(DENIED)?;
            if owner != s.actor {
                subject(db, &owner).await?;
            }
        } else {
            if !s.intake {
                return Err(DENIED);
            }
            s.upload(db).await?;
        }
    }
    let change =
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_CW_REMOVE_FILE)
            .bind(crate::invoice_repository::period::write_time())
            .execute(&mut *db)
            .await?;
    if change.rows_affected() != 1 {
        return Err(DENIED);
    }
    audit(db, "course_submissions.withdrawn", &key, None).await?;
    Ok(json!(true))
}
