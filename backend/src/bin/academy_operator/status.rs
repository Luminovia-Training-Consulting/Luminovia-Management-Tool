use super::*;
// CLI --status has no capacity details or migration SQL. Operational health
// checks use the independent private psql inventory in academy-health.mjs.
pub(super) async fn read(db: &mut PgConnection, t: &Terms) -> Result<Value> {
    let r=sqlx::query("select statement_timestamp()::text as observed,l.starts_at::text,l.expires_at::text,l.grace_until::text,
 to_json(l.expires_at)::text expiry,to_json(l.grace_until)::text grace,a.release_commit access_release
 from private.installation_identity i join private.installation_verified_licence l using(installation_id)
 left join private.academy_course_access a using(installation_id)
 where i.singleton and i.installation_id=$1::text::uuid and i.edition=$2 and l.terms->>'release_commit'=$3")
 .bind(&t.installation_id).bind(&t.edition).bind(&t.release_commit).fetch_one(&mut *db).await?;
    let now = licence::instant(r.try_get("observed")?)?;
    let state = if now < licence::instant(r.try_get("starts_at")?)? {
        "scheduled"
    } else if now < licence::instant(r.try_get("expires_at")?)? {
        "active"
    } else if now < licence::instant(r.try_get("grace_until")?)? {
        "grace"
    } else {
        "expired"
    };
    let access = (r.try_get::<Option<&str>, _>("access_release")?
        == Some(t.release_commit.as_str()))
    .then_some(state);
    let expiry: String = serde_json::from_str(r.try_get("expiry")?)?;
    let grace: String = serde_json::from_str(r.try_get("grace")?)?;
    let found: bool = sqlx::query_scalar(
        "select to_regclass('supabase_migrations.schema_migrations') is not null",
    )
    .fetch_one(&mut *db)
    .await?;
    let ledger = if found {
        let mut count = 0usize;
        let mut last = None;
        sqlx::query("declare academy_ledger no scroll cursor for select version from supabase_migrations.schema_migrations order by version").persistent(false).execute(&mut *db).await?;
        loop {
            let rows = sqlx::query_scalar::<_, String>("fetch forward 1024 from academy_ledger")
                .persistent(false)
                .fetch_all(&mut *db)
                .await?;
            let finished = rows.len() < 1024;
            for version in rows {
                require(version.len() == 14 && version.bytes().all(|c| c.is_ascii_digit()))?;
                count = count.checked_add(1).ok_or("count")?;
                last = Some(version);
            }
            if finished {
                break;
            }
        }
        sqlx::query("close academy_ledger")
            .persistent(false)
            .execute(db)
            .await?;
        json!({"count":count,"last_version":last})
    } else {
        Value::Null
    };
    Ok(
        json!({"installation_id":t.installation_id,"edition":t.edition,"release_commit":t.release_commit,
 "licence_status":state,"licence_expires_at":expiry,"licence_grace_until":grace,"course_access_status":access,"migration_ledger":ledger}),
    )
}
