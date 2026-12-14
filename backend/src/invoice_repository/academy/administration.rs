//! Academy office directory, member role inspection and organisation creation.
use super::{Actor, BAD, CONFLICT, DENIED, Empty, INVALID, Result, target, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

fn organisation(row: &PgRow) -> Result<Value> {
    Ok(json!({
        "id": row.try_get::<&str, _>("id")?,
        "name": row.try_get::<&str, _>("name")?,
        "time_zone": row.try_get::<&str, _>("time_zone")?,
    }))
}

fn member(row: PgRow, actor: &Actor) -> Result<Value> {
    let id: &str = row.try_get("id")?;
    let roles: Vec<String> = row.try_get("roles")?;
    let role = ["management", "client", "lecturer", "participant"]
        .into_iter()
        .find(|candidate| roles.iter().any(|role| role.as_str() == *candidate))
        .ok_or(INVALID)?;
    let active: bool = row.try_get("active")?;
    let confirmed: bool = row.try_get("confirmed")?;
    let delegated: bool = row.try_get("delegated")?;
    let delegated_roles: &[&str] = if delegated {
        &["lecturer", "management"]
    } else {
        &["lecturer"]
    };
    let can_set_active = actor.active_licence && actor.id != id;
    let can_set_management = can_set_active
        && actor.admin
        && roles
            .iter()
            .map(String::as_str)
            .eq(delegated_roles.iter().copied())
        && (delegated || (role == "lecturer" && active && confirmed));
    Ok(json!({
        "id": id,
        "display_name": row.try_get::<&str, _>("display_name")?,
        "active": active,
        "role": role,
        "confirmed": confirmed,
        "management_delegated": delegated,
        "management_version": row.try_get::<i32, _>("version")?,
        "can_set_active": can_set_active,
        "can_set_management": can_set_management,
    }))
}

pub(super) async fn read(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let actor = Actor::read(db).await?;
    if !actor.administrator {
        return Ok(Value::Null);
    }
    let companies = sqlx::query(
        "select id::text,name,time_zone from private.academy_organisations order by name,id limit 200",
    )
    .fetch_all(&mut *db)
    .await?
    .iter()
    .map(organisation)
    .collect::<Result<Vec<_>>>()?;
    let accounts = sqlx::query(
        "select id::text,display_name,active,confirmed,delegated,version,roles
         from private.academy_members order by display_name,id limit 200",
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|row| member(row, &actor))
    .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "can_write": actor.active_licence,
        "can_create_management": actor.active_licence && actor.admin,
        "organisations": companies,
        "accounts": accounts,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Member {
    p_user_id: Option<String>,
}

pub(super) async fn roles(db: &mut PgConnection, input: Member) -> Result<Value> {
    let actor = Actor::read(db)
        .await?
        .require(|a| a.operational && a.admin)?;
    let member_id = uuid(input.p_user_id.as_deref().ok_or(DENIED)?)?;
    if actor.id == member_id {
        return Err(DENIED);
    }
    target(db, "luminovia.academy_member", &member_id).await?;
    role_state(db, actor.active_licence).await
}

pub(super) async fn role_state(db: &mut PgConnection, writable: bool) -> Result<Value> {
    let person = sqlx::query("select active,confirmed from private.academy_members")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let active: bool = person.try_get("active")?;
    let confirmed: bool = person.try_get("confirmed")?;
    let assignments = sqlx::query(
        "select role,id::text,name from private.academy_member_assignments order by role,name,id",
    )
    .fetch_all(&mut *db)
    .await?
    .iter()
    .map(|row| {
        Ok(json!({
            "role": row.try_get::<&str, _>("role")?,
            "organisation_id": row.try_get::<Option<&str>, _>("id")?,
            "organisation_name": row.try_get::<Option<&str>, _>("name")?,
        }))
    })
    .collect::<Result<Vec<_>>>()?;
    // The existing revision hashes PostgreSQL's canonical jsonb text. Both
    // old and new clients can continue using it when saving role changes.
    let serialized = serde_json::to_string(&assignments).map_err(|_| INVALID)?;
    let revision: String = sqlx::query_scalar("select md5(($1::text::jsonb)::text)")
        .bind(serialized)
        .fetch_one(db)
        .await?;
    Ok(json!({
        "roles": assignments,
        "revision": revision,
        "can_write": writable,
        "can_grant": writable && active && confirmed,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Organisation {
    p_request_id: Option<String>,
    p_name: Option<String>,
    p_time_zone: Option<String>,
}

pub(super) async fn lock_administration(db: &mut PgConnection, seats: bool) -> Result<Actor> {
    sqlx::query("select installation_id from private.academy_admin_lock_installation for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if seats {
        sqlx::query(
            "update private.academy_activation_seat set revision=revision+1 returning revision",
        )
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.academy_admin_lock_actor for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.academy_admin_lock_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    Actor::read(db)
        .await?
        .require(|a| a.active_licence && a.administrator)
}

pub(super) async fn create_organisation(
    db: &mut PgConnection,
    input: Organisation,
) -> Result<Value> {
    let actor = lock_administration(db, false).await?;
    let request_id = uuid(input.p_request_id.as_deref().ok_or(BAD)?)?;
    let name = input.p_name.as_deref().ok_or(BAD)?.trim_matches(' ');
    let zone = input.p_time_zone.as_deref().ok_or(BAD)?;
    if !(1..=200).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(BAD);
    }
    let known_zone: bool =
        sqlx::query_scalar("select exists(select from pg_catalog.pg_timezone_names where name=$1)")
            .bind(zone)
            .fetch_one(&mut *db)
            .await?;
    if !known_zone {
        return Err(BAD);
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('academy-local-organisation',0))")
        .execute(&mut *db)
        .await?;
    let previous = sqlx::query(
        "select organisation_id::text,name,time_zone from private.academy_create_requests
         where request_id=$1::text::uuid",
    )
    .bind(&request_id)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(previous) = previous {
        if previous.try_get::<&str, _>("name")? != name
            || previous.try_get::<&str, _>("time_zone")? != zone
        {
            return Err(CONFLICT);
        }
        let company = sqlx::query(
            "select id::text,name,time_zone from private.academy_create_organisation
             where id=$1::text::uuid",
        )
        .bind(previous.try_get::<&str, _>("organisation_id")?)
        .fetch_optional(db)
        .await?
        .ok_or(CONFLICT)?;
        return organisation(&company);
    }
    let duplicate: bool = sqlx::query_scalar(
        "select exists(select from private.academy_create_organisation where lower(name)=lower($1))",
    )
    .bind(name)
    .fetch_one(&mut *db)
    .await?;
    if duplicate {
        return Err(CONFLICT);
    }
    let company = sqlx::query(
        "insert into private.academy_create_organisation(name,time_zone) values($1,$2)
         returning id::text,name,time_zone",
    )
    .bind(name)
    .bind(zone)
    .fetch_one(&mut *db)
    .await?;
    let id: &str = company.try_get("id")?;
    sqlx::query(
        "insert into private.academy_create_requests(actor_id,request_id,name,time_zone,organisation_id)
         values($1::text::uuid,$2::text::uuid,$3,$4,$5::text::uuid)",
    )
    .bind(&actor.id)
    .bind(&request_id)
    .bind(name)
    .bind(zone)
    .bind(id)
    .execute(&mut *db)
    .await?;
    sqlx::query(
        "insert into private.academy_create_audit(actor_id,action,resource_id,details)
         values($1::text::uuid,'academy.organisation.created',$2::text::uuid,'{}'::jsonb)",
    )
    .bind(&actor.id)
    .bind(id)
    .execute(db)
    .await?;
    organisation(&company)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Delegation {
    p_user_id: Option<String>,
    p_enabled: Option<bool>,
    p_expected_version: Option<i32>,
}

pub(super) async fn set_management(db: &mut PgConnection, input: Delegation) -> Result<Value> {
    let member_id = uuid(input.p_user_id.as_deref().ok_or(BAD)?)?;
    let enable = input.p_enabled.ok_or(BAD)?;
    let expected = input.p_expected_version.filter(|v| *v >= 0).ok_or(BAD)?;
    let actor = lock_administration(db, false).await?.require(|a| a.admin)?;
    if actor.id == member_id {
        return Err(DENIED);
    }
    target(db, "luminovia.academy_member", &member_id).await?;
    sqlx::query("select id from private.academy_manage_member_lock for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.academy_manage_role_lock order by role for share")
        .fetch_all(&mut *db)
        .await?;
    let previous =
        sqlx::query("select enabled,version from private.academy_manage_delegation for update")
            .fetch_optional(&mut *db)
            .await?;
    let current = previous
        .as_ref()
        .map(|row| row.try_get("enabled"))
        .transpose()?
        .unwrap_or(false);
    let version: i32 = previous
        .as_ref()
        .map(|row| row.try_get("version"))
        .transpose()?
        .unwrap_or(0);
    let person = managed_member(db).await?;
    let roles: Vec<String> = person.try_get("roles")?;
    let expected_roles: &[&str] = if current {
        &["lecturer", "management"]
    } else {
        &["lecturer"]
    };
    if !roles
        .iter()
        .map(String::as_str)
        .eq(expected_roles.iter().copied())
        || (enable
            && !(person.try_get::<bool, _>("active")? && person.try_get::<bool, _>("confirmed")?))
    {
        return Err(DENIED);
    }
    if expected != version {
        return Err(CONFLICT);
    }
    if current == enable {
        return member(person, &actor);
    }

    let action = if enable {
        sqlx::query("insert into private.academy_manage_management_role(user_id,role) values($1::text::uuid,'management')")
            .bind(&member_id)
            .execute(&mut *db)
            .await?;
        "academy.management.delegated"
    } else {
        let deleted = sqlx::query(
            "delete from private.academy_manage_management_role where user_id=$1::text::uuid",
        )
        .bind(&member_id)
        .execute(&mut *db)
        .await?;
        if deleted.rows_affected() != 1 {
            return Err(CONFLICT);
        }
        "academy.management.revoked"
    };
    let revision = version.checked_add(1).ok_or(CONFLICT)?;
    if previous.is_some() {
        let changed = sqlx::query(
            "update private.academy_manage_delegation
             set enabled=$1,version=$2,updated_by=$3::text::uuid,updated_at=clock_timestamp()
             where user_id=$4::text::uuid",
        )
        .bind(enable)
        .bind(revision)
        .bind(&actor.id)
        .bind(&member_id)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(CONFLICT);
        }
    } else {
        sqlx::query(
            "insert into private.academy_manage_delegation(user_id,enabled,version,updated_by)
             values($1::text::uuid,$2,$3,$4::text::uuid)",
        )
        .bind(&member_id)
        .bind(enable)
        .bind(revision)
        .bind(&actor.id)
        .execute(&mut *db)
        .await?;
    }
    sqlx::query(
        "insert into private.academy_manage_audit(actor_id,action,resource_id,details)
         values($1::text::uuid,$2,$3::text::uuid,$4::text::jsonb)",
    )
    .bind(&actor.id)
    .bind(action)
    .bind(&member_id)
    .bind(json!({"enabled":enable}).to_string())
    .execute(&mut *db)
    .await?;
    member(managed_member(db).await?, &actor)
}

async fn managed_member(db: &mut PgConnection) -> Result<PgRow> {
    sqlx::query(
        "select id::text,display_name,active,confirmed,delegated,version,roles
        from private.academy_members",
    )
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Activation {
    p_user_id: Option<String>,
    p_active: Option<bool>,
    p_expected_active: Option<bool>,
}

async fn seat_usage(db: &mut PgConnection) -> Result<PgRow> {
    sqlx::query("select seat_limit,occupied,reserved from private.academy_seat_usage")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}

pub(super) async fn set_active(db: &mut PgConnection, input: Activation) -> Result<Value> {
    let member_id = uuid(input.p_user_id.as_deref().ok_or(BAD)?)?;
    let desired = input.p_active.ok_or(BAD)?;
    let expected = input.p_expected_active.ok_or(BAD)?;
    let actor = lock_administration(db, true).await?;
    if actor.id == member_id {
        return Err(DENIED);
    }
    target(db, "luminovia.academy_member", &member_id).await?;
    let previous: bool =
        sqlx::query_scalar("select active from private.academy_activation_member for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    sqlx::query("select role from private.academy_activation_member_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    let person = managed_member(db).await?;
    if desired == previous {
        return member(person, &actor);
    }
    if expected != previous {
        return Err(CONFLICT);
    }
    if desired {
        let seat = seat_usage(db).await?;
        let limit = seat
            .try_get::<Option<i64>, _>("seat_limit")?
            .ok_or(DENIED)?;
        if seat.try_get::<i64, _>("occupied")? >= limit && !seat.try_get::<bool, _>("reserved")? {
            return Err(CONFLICT);
        }
    }
    sqlx::query("update private.academy_activation_member set active=$1")
        .bind(desired)
        .execute(&mut *db)
        .await?;
    let action = if desired {
        "academy.account.reactivated"
    } else {
        "academy.account.suspended"
    };
    sqlx::query(
        "insert into private.academy_activation_audit(actor_id,action,resource_id,details)
        values($1::text::uuid,$2,$3::text::uuid,$4::text::jsonb)",
    )
    .bind(&actor.id)
    .bind(action)
    .bind(&member_id)
    .bind(json!({"previous_active":previous,"active":desired}).to_string())
    .execute(&mut *db)
    .await?;
    member(managed_member(db).await?, &actor)
}

pub(super) async fn licence_receipt(db: &mut PgConnection, _: Empty) -> Result<Value> {
    use crate::invoice_repository::records::instant;

    let actor = Actor::read(db).await?.require(|a| a.admin)?;
    let limits = sqlx::query(
        "select issued_at::text,starts_at::text,expires_at::text,grace_until::text,storage_limit,storage_used,api_requests_per_minute
         from private.academy_licence_limits",
    ).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let seat = seat_usage(db).await?;
    let seat_limit: i64 = seat.try_get("seat_limit")?;
    let occupied: i64 = seat.try_get("occupied")?;
    let storage_limit: i64 = limits.try_get("storage_limit")?;
    let used: i64 = limits.try_get("storage_used")?;
    Ok(json!({
        "state":if actor.active_licence {"active"} else {"grace"},
        "issued_at":instant(limits.try_get("issued_at")?)?,
        "starts_at":instant(limits.try_get("starts_at")?)?,
        "expires_at":instant(limits.try_get("expires_at")?)?,
        "grace_until":instant(limits.try_get("grace_until")?)?,
        "seats":{"limit":seat_limit,"occupied":occupied,"available":seat_limit.saturating_sub(occupied).max(0)},
        "storage":{"limit_bytes":storage_limit,"used_bytes":used,"available_bytes":storage_limit.saturating_sub(used).max(0)},
        "api_requests_per_minute":limits.try_get::<i64,_>("api_requests_per_minute")?,
    }))
}
