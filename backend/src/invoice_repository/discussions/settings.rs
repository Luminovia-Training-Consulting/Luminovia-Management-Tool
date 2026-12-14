use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
    p_run_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_run_id: Value,
    p_global: bool,
    p_enabled: bool,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Origin {
    p_room: String,
    p_user: String,
    p_independent: bool,
}
struct Scope {
    org: Option<String>,
    admin: bool,
    writable: bool,
    internal: bool,
}
async fn context(db: &mut PgConnection, run: Option<String>, global: bool) -> Result<Scope> {
    sqlx::query("select set_config('luminovia.discussion_run',$1,true),set_config('luminovia.discussion_global',$2,true)")
 .bind(run.as_deref().map(id).transpose()?.unwrap_or_default()).bind(global.to_string()).execute(&mut *db).await?;
    let (org, admin, writable, internal) = sqlx::query_as(
        "select organisation_id::text,admin,writable,internal from private.discussion_protection",
    )
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    Ok(Scope {
        org,
        admin,
        writable,
        internal,
    })
}
async fn state(db: &mut PgConnection, c: Scope) -> Result<Value> {
    let (enabled, version): (bool, i32) =
        sqlx::query_as("select enabled,version from private.discussion_settings where platform")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(INVALID)?;
    let global = if c.admin {
        json!({"enabled":enabled,"version":version})
    } else {
        Value::Null
    };
    let company = if c.org.is_some() {
        let (enabled, version): (bool, i32) = sqlx::query_as(
            "select enabled,version from private.discussion_settings where not platform",
        )
        .fetch_optional(db)
        .await?
        .unwrap_or((false, 0));
        json!({"enabled":enabled,"version":version})
    } else {
        Value::Null
    };
    Ok(json!({"global":global,"company":company,"global_enforced":enabled,"can_write":c.writable}))
}
pub(super) async fn read(db: &mut PgConnection, p: Read) -> Result<Value> {
    let c = context(db, p.p_run_id, false).await?;
    state(db, c).await
}
pub(super) async fn change(db: &mut PgConnection, p: Change) -> Result<Value> {
    let run = optional(p.p_run_id)?;
    if p.p_expected_version < 0 || (!p.p_global && run.is_none()) {
        return Err(BAD);
    }
    let c = context(db, run, p.p_global).await?;
    if !c.internal {
        require(
            db,
            "select singleton from private.discussion_identity for share",
        )
        .await?;
    }
    if c.org.is_some() {
        require(db, "select id from private.discussion_run for share").await?;
        company(db, c.internal).await?;
    }
    actor(db).await?;
    if !c.admin {
        require(
            db,
            "select user_id from private.discussion_client for share",
        )
        .await?;
    }
    let target = if p.p_global {
        None
    } else {
        Some(c.org.as_deref().ok_or(DENIED)?)
    };
    sqlx::query("insert into private.discussion_change(organisation_id) values($1::text::uuid) on conflict do nothing").bind(target).execute(&mut *db).await?;
    let (enabled, version): (bool, i32) =
        sqlx::query_as("select enabled,version from private.discussion_change for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if version != p.p_expected_version {
        if p.p_expected_version.checked_add(1) != Some(version) || enabled != p.p_enabled {
            return Err(STALE);
        }
    } else if enabled != p.p_enabled {
        let update = sqlx::query(
            "update private.discussion_change set enabled=$1,version=$3 where version=$2",
        )
        .bind(p.p_enabled)
        .bind(version)
        .bind(version.checked_add(1).ok_or(STALE)?)
        .execute(&mut *db)
        .await?;
        if update.rows_affected() != 1 {
            return Err(STALE);
        }
        audit(
            db,
            "course_chat.protection_changed",
            target,
            json!({"scope":if p.p_global{"global"}else{"company"},"enabled":p.p_enabled}),
        )
        .await?;
    }
    state(db, c).await
}
pub(super) async fn resolve(db: &mut PgConnection, p: Origin) -> Result<Value> {
    let room = id(&p.p_room)?;
    let user = id(&p.p_user)?;
    sqlx::query("select set_config('luminovia.discussion_room',$1,true),set_config('luminovia.discussion_user',$2,true)")
 .bind(&room).bind(&user).execute(&mut *db).await?;
    require(db, "select id from private.discussion_manage for update").await?;
    let (owned, assigned, enrolled): (Option<bool>, bool, bool) =
        sqlx::query_as("select owned,assigned,enrolled from private.discussion_assignment")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    let related = assigned || enrolled;
    if !p.p_independent && (owned.unwrap_or(false) || !related) {
        return Err(BAD);
    }
    let updated =
        sqlx::query("update private.discussion_origin set manual=$1,assignment=$2,unknown=false")
            .bind(p.p_independent)
            .bind(related)
            .execute(&mut *db)
            .await?;
    if updated.rows_affected() == 0 {
        sqlx::query("insert into private.discussion_origin(room_id,user_id,manual,assignment,unknown) values($1::text::uuid,$2::text::uuid,$3,$4,false)").bind(&room).bind(&user).bind(p.p_independent).bind(related).execute(&mut *db).await?;
    }
    audit(
        db,
        "chat.membership_origin_resolved",
        Some(&room),
        json!({"user_id":user,"independent":p.p_independent}),
    )
    .await?;
    Ok(Value::Null)
}
