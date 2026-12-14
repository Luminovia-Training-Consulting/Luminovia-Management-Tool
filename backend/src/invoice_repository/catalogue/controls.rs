//! A takeover waiver changes only the document gate, never role membership,
//! activity or availability. Serialize account changes with the role editor.
use super::*;
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Lecturer,
    Organisation,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    p_id: String,
    p_kind: Kind,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Decision {
    p_id: String,
    p_kind: Kind,
    p_exempt: bool,
    p_expected: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Activation {
    p_user_id: String,
    p_active: bool,
}
async fn current(db: &mut PgConnection, key: &str, kind: Kind, write: bool) -> Result<bool> {
    let a = actor(db, Some(key), write, write).await?;
    if !flag(&a, "admin")? && !flag(&a, "owner")? {
        return Err(DENIED);
    }
    let (lock, read) = match kind {
        Kind::Lecturer => (
            "select id from private.takeover_write_profiles for no key update",
            "select exempt from private.takeover_people",
        ),
        Kind::Organisation => (
            "select id from private.takeover_write_companies for no key update",
            "select exempt from private.takeover_companies",
        ),
    };
    if write {
        sqlx::query(lock)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query_scalar(read)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn exemption(db: &mut PgConnection, p: Target) -> Result<Value> {
    Ok(Value::Bool(
        current(db, &id(&p.p_id)?, p.p_kind, false).await?,
    ))
}
pub(super) async fn change(db: &mut PgConnection, p: Decision) -> Result<Value> {
    let key = id(&p.p_id)?;
    let before = current(db, &key, p.p_kind, true).await?;
    if before == p.p_exempt {
        return Ok(json!(before));
    }
    if before != p.p_expected {
        return Err(STALE);
    }
    let (kind, sql) = match (p.p_kind, p.p_exempt) {
        (Kind::Lecturer, true) => (
            "lecturer",
            "insert into private.takeover_write_people(lecturer_id) values($1::text::uuid)",
        ),
        (Kind::Lecturer, false) => (
            "lecturer",
            "delete from private.takeover_write_people where lecturer_id=$1::text::uuid",
        ),
        (Kind::Organisation, true) => (
            "organisation",
            "insert into private.takeover_write_orgs(organisation_id) values($1::text::uuid)",
        ),
        (Kind::Organisation, false) => (
            "organisation",
            "delete from private.takeover_write_orgs where organisation_id=$1::text::uuid",
        ),
    };
    if sqlx::query(sql)
        .bind(&key)
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(STALE);
    }
    audit(
        db,
        &key,
        "assignment.takeover_exemption_changed",
        json!({"kind":kind,"exempt":p.p_exempt}),
    )
    .await?;
    Ok(json!(p.p_exempt))
}
pub(super) async fn protect_admin(db: &mut PgConnection) -> Result<()> {
    if !sqlx::query_scalar::<_, bool>("select available from private.other_active_admin")
        .fetch_optional(db)
        .await?
        .unwrap_or(false)
    {
        return Err(DENIED);
    }
    Ok(())
}
pub(super) async fn activate(db: &mut PgConnection, p: Activation) -> Result<Value> {
    let user = id(&p.p_user_id)?;
    let a = actor(db, Some(&user), true, true).await?;
    if !flag(&a, "users")? || !flag(&a, "roles")? || text(&a, "id")? == user {
        return Err(DENIED);
    }
    let previous =
        sqlx::query_scalar::<_, bool>("select active from private.activation_profile for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    profile::load(db, &a, false, false).await?;
    if previous == p.p_active {
        return Ok(Value::Null);
    }
    if previous
        && sqlx::query(
            "select role from private.catalogue_roles where role in ('admin','owner') limit 1",
        )
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        protect_admin(db).await?
    }
    sqlx::query(
        "update private.activation_profile set active=$1 where id=$2::text::uuid returning id",
    )
    .bind(p.p_active)
    .bind(&user)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    audit(
        db,
        &user,
        if p.p_active {
            "user.activated"
        } else {
            "user.deactivated"
        },
        json!({"previous_active":previous,"active":p.p_active}),
    )
    .await?;
    Ok(Value::Null)
}
