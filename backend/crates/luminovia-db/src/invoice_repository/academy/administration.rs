//! Academy office directory, member role inspection and organisation creation.
use super::{Actor, BAD, CONFLICT, DENIED, Empty, INVALID, Result, target, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
mod manage_dao;
pub use manage_dao::academy_manage_delegation_hooks;
mod setup_dao;

fn organisation((id, name, time_zone): setup_dao::Organisation) -> Value {
    json!({"id":id,"name":name,"time_zone":time_zone})
}

fn member(row: setup_dao::Member, actor: &Actor) -> Result<Value> {
    let setup_dao::Member {
        id,
        display_name,
        active,
        confirmed,
        delegated,
        version,
        roles,
    } = row;
    let role = ["management", "client", "lecturer", "participant"]
        .into_iter()
        .find(|candidate| roles.iter().any(|role| role.as_str() == *candidate))
        .ok_or(INVALID)?;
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
        "display_name": display_name,
        "active": active,
        "role": role,
        "confirmed": confirmed,
        "management_delegated": delegated,
        "management_version": version.unwrap_or_default(),
        "can_set_active": can_set_active,
        "can_set_management": can_set_management,
    }))
}

pub(super) async fn read(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let actor = Actor::read(db).await?;
    if !actor.administrator {
        return Ok(Value::Null);
    }
    let companies: Vec<_> = setup_dao::organisations(db)
        .await?
        .into_iter()
        .map(organisation)
        .collect();
    let accounts = setup_dao::members(db)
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
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademyMemberRolesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Member {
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
    let (active, confirmed) = setup_dao::person(db).await?.ok_or(DENIED)?;
    let assignments = setup_dao::assignments(db)
        .await?
        .into_iter()
        .map(|(role, id, name)| json!({"role":role,"organisation_id":id,"organisation_name":name}))
        .collect();
    // The existing revision hashes PostgreSQL's canonical jsonb text. Both
    // old and new clients can continue using it when saving role changes.
    let assignments = Value::Array(assignments);
    let canonical = crate::invoice_repository::canonical::canonical(&assignments);
    let revision = crate::invoice_repository::request_keys::fingerprint(canonical.as_bytes());
    Ok(json!({
        "roles": assignments,
        "revision": revision,
        "can_write": writable,
        "can_grant": writable && active && confirmed,
    }))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademyCreateOrganisationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Organisation {
    p_request_id: Option<String>,
    p_name: Option<String>,
    p_time_zone: Option<String>,
}

pub(super) async fn lock_administration(db: &mut PgConnection, seats: bool) -> Result<Actor> {
    setup_dao::lock_installation(db).await?;
    if seats {
        super::seat_revision::SeatWriter::Activation
            .advance(db)
            .await?;
    }
    setup_dao::lock_actor(db).await?;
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
    if !(1..=200).contains(&name.chars().count())
        || name.chars().any(char::is_control)
        || !crate::invoice_repository::period::known_zone(zone)
    {
        return Err(BAD);
    }
    setup_dao::lock_create(db).await?;
    if let Some((id, prior_name, prior_zone)) = setup_dao::prior(db, &request_id).await? {
        if prior_name != name || prior_zone != zone {
            return Err(CONFLICT);
        }
        let company = setup_dao::organisation(db, &id).await?.ok_or(CONFLICT)?;
        return Ok(organisation(company));
    }
    if setup_dao::duplicate(db, name).await? {
        return Err(CONFLICT);
    }
    crate::invoice_repository::period::arm_stored_zone(db, zone).await?;
    let company = setup_dao::create(db, name, zone).await?;
    setup_dao::record_request(db, &actor.id, &request_id, name, zone, &company.0).await?;
    setup_dao::audit(db, &actor.id, &company.0).await?;
    Ok(organisation(company))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademySetManagementInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Delegation {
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
    let previous = manage_dao::lock_management(db).await?;
    let (current, version) = previous.unwrap_or_default();
    let person = setup_dao::member(db).await?;
    let roles = &person.roles;
    let expected_roles: &[&str] = if current {
        &["lecturer", "management"]
    } else {
        &["lecturer"]
    };
    if !roles
        .iter()
        .map(String::as_str)
        .eq(expected_roles.iter().copied())
        || (enable && !(person.active && person.confirmed))
    {
        return Err(DENIED);
    }
    if expected != version {
        return Err(CONFLICT);
    }
    if current == enable {
        return member(person, &actor);
    }

    if !manage_dao::change_role(db, &member_id, enable).await? {
        return Err(CONFLICT);
    }
    let action = if enable {
        "academy.management.delegated"
    } else {
        "academy.management.revoked"
    };
    let revision = version.checked_add(1).ok_or(CONFLICT)?;
    if previous.is_some() {
        if !manage_dao::update_delegation(
            db,
            &member_id,
            enable,
            revision,
            version,
            &actor.id,
            jiff::Timestamp::now().to_string(),
        )
        .await?
        {
            return Err(CONFLICT);
        }
    } else {
        manage_dao::insert_delegation(db, &member_id, enable, revision, &actor.id).await?;
    }
    manage_dao::audit_management(db, &actor.id, action, &member_id, json!({"enabled":enable}))
        .await?;
    member(setup_dao::member(db).await?, &actor)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademySetMemberActiveInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Activation {
    p_user_id: Option<String>,
    p_active: Option<bool>,
    p_expected_active: Option<bool>,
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
    let previous = manage_dao::lock_activation(db).await?;
    let person = setup_dao::member(db).await?;
    if desired == previous {
        return member(person, &actor);
    }
    if expected != previous {
        return Err(CONFLICT);
    }
    if desired {
        let seat = super::seats::signed(db).await?;
        if seat.full() && !seat.reserved {
            return Err(CONFLICT);
        }
    }
    manage_dao::set_active(db, desired).await?;
    let action = if desired {
        "academy.account.reactivated"
    } else {
        "academy.account.suspended"
    };
    manage_dao::audit_activation(
        db,
        &actor.id,
        action,
        &member_id,
        json!({"previous_active":previous,"active":desired}),
    )
    .await?;
    member(setup_dao::member(db).await?, &actor)
}

pub(super) async fn licence_receipt(db: &mut PgConnection, _: Empty) -> Result<Value> {
    use crate::invoice_repository::records::instant;

    let actor = Actor::read(db).await?.require(|a| a.admin)?;
    let limits = manage_dao::licence(db).await?;
    let seat = super::seats::signed(db).await?;
    let seat_limit = seat.limit;
    let occupied = seat.occupied;
    let storage_limit = limits.storage;
    use crate::invoice_repository::storage_usage::{self, Scope};
    let used = storage_usage::bytes(db, Scope::Academy).await?;
    Ok(json!({
        "state":if actor.active_licence {"active"} else {"grace"},
        "issued_at":instant(&limits.issued)?,
        "starts_at":instant(&limits.starts)?,
        "expires_at":instant(&limits.expires)?,
        "grace_until":instant(&limits.grace)?,
        "seats":{"limit":seat_limit,"occupied":occupied,"available":seat_limit.saturating_sub(occupied).max(0)},
        "storage":{"limit_bytes":storage_limit,"used_bytes":used,"available_bytes":storage_limit.saturating_sub(used).max(0)},
        "api_requests_per_minute":limits.api_requests,
    }))
}
