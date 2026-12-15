//! Change a single Academy role/company assignment while retaining the last
//! role, completed-course history and account provisioning provenance.
use super::{BAD, CONFLICT, DENIED, INVALID, Result, administration, target, uuid};
use crate::invoice_repository::period as clock;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_user_id: Option<String>,
    p_role: Option<Role>,
    p_organisation_id: Option<String>,
    p_enabled: Option<bool>,
    p_expected_revision: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Role {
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
        sqlx::query("select id from private.academy_role_organisation where (not $1 or archived_at is null) for share")
            .bind(enabled).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    }
    sqlx::query("select id from private.academy_role_member for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.academy_role_role_lock order by role for update")
        .fetch_all(&mut *db)
        .await?;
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
    sqlx::query(crate::admin_activity::ACADEMY_ROLE_AUDIT)
        .bind(&actor.id)
        .bind(&member)
        .bind(json!({"role":role.as_str(),"organisation_id":company,"enabled":enabled}).to_string())
        .execute(&mut *db)
        .await?;
    administration::role_state(db, true).await
}

async fn grant(db: &mut PgConnection, role: Role, actor: &str, lecturer: bool) -> Result<()> {
    sqlx::query(crate::invoice_repository::business_activity::CREATED_ACADEMY_ROLE_ASSIGNMENT)
        .execute(&mut *db)
        .await?;
    match role {
        Role::Client => {
            let existing = sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_ROLE_CLIENT,
            )
            .execute(&mut *db)
            .await?;
            if existing.rows_affected() == 0 {
                sqlx::query(
                    crate::invoice_repository::business_activity::CREATED_ACADEMY_ROLE_CLIENT,
                )
                .execute(db)
                .await?;
            }
        }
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
    use crate::invoice_repository::business_activity as journal;
    let version: Option<i32> = sqlx::query_scalar(
        "select version from private.academy_role_delegation where $1 or enabled for update",
    )
    .bind(grant)
    .fetch_optional(&mut *db)
    .await?;
    let Some(version) = version else {
        if grant {
            let added = sqlx::query(journal::CREATED_ACADEMY_ROLE_DELEGATION)
                .bind(actor)
                .execute(db)
                .await?;
            if added.rows_affected() != 1 {
                return Err(CONFLICT);
            }
        }
        return Ok(());
    };
    let statement = if grant {
        journal::UPDATED_ACADEMY_ROLE_DELEGATION
    } else {
        journal::UPDATED_ACADEMY_ROLE_DELEGATION_2
    };
    let saved = sqlx::query(statement)
        .bind(actor)
        .bind(version.checked_add(1).ok_or(CONFLICT)?)
        .bind(version)
        .bind(jiff::Timestamp::now().to_string())
        .execute(db)
        .await?;
    if saved.rows_affected() != 1 {
        return Err(CONFLICT);
    }
    Ok(())
}

async fn grant_participant(db: &mut PgConnection, actor: &str) -> Result<()> {
    let link: String = sqlx::query_scalar(
        "insert into private.academy_role_participant_link
         (organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
         select organisation_id,$1::text::uuid,$3::text::uuid,luminovia_user_id,id,'accepted',$2::text::timestamptz
         from private.academy_role_target returning id::text",
    )
    .bind(actor).bind(clock::deadline(jiff::Timestamp::now(),7*86400)?).bind(crate::invoice_repository::request_keys::fresh()?)
    .fetch_one(&mut *db)
    .await?;
    let current: Option<i32> =
        sqlx::query_scalar("select version from private.academy_role_participant for update")
            .fetch_optional(&mut *db)
            .await?;
    let saved = if let Some(version) = current {
        sqlx::query(crate::invoice_repository::business_activity::UPDATED_ACADEMY_ROLE_PARTICIPANT)
            .bind(&link)
            .bind(actor)
            .bind(version.checked_add(1).ok_or(CONFLICT)?)
            .bind(version)
            .bind(jiff::Timestamp::now().to_string())
            .execute(db)
            .await?
    } else {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_ACADEMY_ROLE_PARTICIPANT)
            .bind(&link)
            .bind(actor)
            .bind(jiff::Timestamp::now().to_string())
            .execute(db)
            .await?
    };
    if saved.rows_affected() != 1 {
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
        (Role::Client, true) => {
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_ROLE_CLIENT_2)
                .bind(crate::invoice_repository::period::write_time()).execute(&mut *db).await?;
        }
        (Role::Participant, true) => {
            let version:Option<i32>=sqlx::query_scalar(
                "select version from private.academy_role_participant where status='active' for update"
            ).fetch_optional(&mut *db).await?;
            if let Some(version) = version {
                let saved=sqlx::query(
                    crate::invoice_repository::business_activity::UPDATED_ACADEMY_ROLE_PARTICIPANT_2,
                )
                .bind(version.checked_add(1).ok_or(CONFLICT)?)
                .bind(version)
                .bind(jiff::Timestamp::now().to_string())
        .execute(&mut *db)
                .await?;
                if saved.rows_affected() != 1 {
                    return Err(CONFLICT);
                }
            }
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_ROLE_ENROLMENTS)
                .bind(crate::invoice_repository::period::write_time()).execute(&mut *db).await?;
        }
        _ => {}
    }
    if !remaining {
        sqlx::query(crate::invoice_repository::business_activity::DELETED_ACADEMY_ROLE_ASSIGNMENT)
            .execute(&mut *db)
            .await?;
        if matches!(role, Role::Lecturer | Role::Management) {
            delegation(db, actor, false).await?;
        }
    }
    Ok(())
}
