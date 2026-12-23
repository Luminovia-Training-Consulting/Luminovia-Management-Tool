//! Change a single Academy role/company assignment while retaining the last
//! role, completed-course history and account provisioning provenance.
use super::{BAD, CONFLICT, DENIED, INVALID, Result, administration, target, uuid};
use crate::invoice_repository::period as clock;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
#[path = "member_roles/dao.rs"]
mod dao;
pub use dao::{
    academy_assignment_signatures, academy_enrolment_signature, academy_removal_signature,
    academy_role_hooks,
};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademySetMemberRoleInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    p_user_id: Option<String>,
    p_role: Option<Role>,
    p_organisation_id: Option<String>,
    p_enabled: Option<bool>,
    p_expected_revision: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademyMemberRole"))]
#[serde(rename_all = "snake_case")]
pub(crate) enum Role {
    Management,
    Client,
    Lecturer,
    Participant,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Self::Management => "management",
            Self::Client => "client",
            Self::Lecturer => "lecturer",
            Self::Participant => "participant",
        }
    }

    fn company(self) -> bool {
        matches!(self, Self::Client | Self::Participant)
    }
}

pub(super) async fn change(db: &mut PgConnection, input: Change) -> Result<Value> {
    let member = uuid(input.p_user_id.as_deref().ok_or(BAD)?)?;
    let role = input.p_role.ok_or(BAD)?;
    let enabled = input.p_enabled.ok_or(BAD)?;
    let revision = input
        .p_expected_revision
        .as_deref()
        .filter(|value| {
            value.len() == 32 && value.bytes().all(|c| matches!(c,b'0'..=b'9' | b'a'..=b'f'))
        })
        .ok_or(BAD)?;
    let company = input.p_organisation_id.as_deref().map(uuid).transpose()?;
    if (company.is_some() && !role.company()) || (enabled && role.company() && company.is_none()) {
        return Err(BAD);
    }
    let actor = administration::lock_administration(db, true)
        .await?
        .require(|a| a.admin && a.operational)?;
    if actor.id == member {
        return Err(DENIED);
    }
    target(db, "luminovia.academy_member", &member).await?;
    target(db, "luminovia.academy_role", role.as_str()).await?;
    if let Some(company) = company.as_deref() {
        target(db, "luminovia.academy_organisation", company).await?;
        dao::lock_organisation(db, enabled).await?;
    }
    dao::lock_member(db).await?;
    dao::lock_roles(db).await?;
    let previous = administration::role_state(db, true).await?;
    if previous["revision"].as_str() != Some(revision) {
        return Err(CONFLICT);
    }
    let assignments = previous["roles"].as_array().ok_or(INVALID)?;
    let matching_role = |item: &&Value| item["role"].as_str() == Some(role.as_str());
    let existing = assignments
        .iter()
        .filter(matching_role)
        .any(|item| item["organisation_id"].as_str() == company.as_deref());
    if existing == enabled {
        return Ok(previous);
    }
    if enabled {
        if previous["can_grant"].as_bool() != Some(true) {
            return Err(DENIED);
        }
        let lecturer = assignments.iter().any(|item| item["role"] == "lecturer");
        grant(db, role, &actor.id, lecturer).await?;
    } else {
        if assignments.len() <= 1 {
            return Err(CONFLICT);
        }
        let remaining = assignments
            .iter()
            .filter(matching_role)
            .any(|item| item["organisation_id"].as_str() != company.as_deref());
        revoke(db, role, &actor.id, company.is_some(), remaining).await?;
    }
    dao::audit(
        db,
        &actor.id,
        &member,
        json!({"role":role.as_str(),"organisation_id":company,"enabled":enabled}).to_string(),
    )
    .await?;
    administration::role_state(db, true).await
}

async fn grant(db: &mut PgConnection, role: Role, actor: &str, lecturer: bool) -> Result<()> {
    dao::grant_assignment(db).await?;
    match role {
        Role::Client => dao::grant_client(db).await?,
        Role::Participant => grant_participant(db, actor).await?,
        Role::Management if lecturer => delegation(db, actor, true).await?,
        Role::Management | Role::Lecturer => {}
    }
    Ok(())
}

// Membership and delegation views target one locked Academy account.
// A missing grant may be created, but a stale update must never turn into
// an insert. Revoking an absent or disabled grant is a no-op.
async fn delegation(db: &mut PgConnection, actor: &str, grant: bool) -> Result<()> {
    let version = dao::delegation_version(db, grant).await?;
    let Some(version) = version else {
        if grant && !dao::create_delegation(db, actor).await? {
            return Err(CONFLICT);
        }
        return Ok(());
    };
    let next = version.checked_add(1).ok_or(CONFLICT)?;
    if !dao::update_delegation(
        db,
        actor,
        grant,
        next,
        version,
        jiff::Timestamp::now().to_string(),
    )
    .await?
    {
        return Err(CONFLICT);
    }
    Ok(())
}

async fn grant_participant(db: &mut PgConnection, actor: &str) -> Result<()> {
    let link = dao::create_participant_link(
        db,
        actor,
        &clock::deadline(jiff::Timestamp::now(), 7 * 86400)?,
        &crate::invoice_repository::request_keys::fresh()?,
    )
    .await?;
    let current = dao::participant_version(db).await?;
    let saved = if let Some(version) = current {
        dao::update_participant(
            db,
            &link,
            actor,
            version.checked_add(1).ok_or(CONFLICT)?,
            version,
            jiff::Timestamp::now().to_string(),
        )
        .await?
    } else {
        dao::create_participant(db, &link, actor, jiff::Timestamp::now().to_string()).await?
    };
    if !saved {
        return Err(CONFLICT);
    }
    Ok(())
}

async fn revoke(
    db: &mut PgConnection,
    role: Role,
    actor: &str,
    scoped: bool,
    remaining: bool,
) -> Result<()> {
    match (role, scoped) {
        (Role::Client, true) => dao::revoke_client(db, clock::write_time()).await?,
        (Role::Participant, true) => {
            if let Some(version) = dao::active_participant_version(db).await? {
                let next = version.checked_add(1).ok_or(CONFLICT)?;
                if !dao::revoke_participant(db, next, version, jiff::Timestamp::now().to_string())
                    .await?
                {
                    return Err(CONFLICT);
                }
            }
            dao::revoke_enrolments(db, clock::write_time()).await?;
        }
        _ => {}
    }
    if !remaining {
        dao::revoke_assignment(db).await?;
        if matches!(role, Role::Lecturer | Role::Management) {
            delegation(db, actor, false).await?;
        }
    }
    Ok(())
}
