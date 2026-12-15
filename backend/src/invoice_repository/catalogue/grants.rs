//! Role edits bind the reviewed set, optional client membership and learner
//! placement to one transaction. Never accept a caller-supplied actor.
use super::*;
use crate::invoice_repository::{participants, period::stamp, role_admission};
use jiff::SignedDuration;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Apply {
    p_user_id: String,
    p_roles: Vec<String>,
    p_expected_roles: Vec<String>,
    p_organisation_id: Option<String>,
    p_participant_organisation_id: Option<String>,
    p_participant_class_id: Option<String>,
}
impl CatalogueRequest {
    pub(in crate::invoice_repository) fn checked_roles(
        user: String,
        roles: Vec<String>,
        expected: Vec<String>,
        company: Option<String>,
        placement: Option<String>,
        class: Option<String>,
    ) -> Self {
        Self(Action::GrantRoles(Apply {
            p_user_id: user,
            p_roles: roles,
            p_expected_roles: expected,
            p_organisation_id: company,
            p_participant_organisation_id: placement,
            p_participant_class_id: class,
        }))
    }
}
fn normalize(mut v: Vec<String>) -> Result<Vec<String>> {
    if v.len() > 7
        || v.iter().any(|r| {
            !matches!(
                r.as_str(),
                "admin"
                    | "management"
                    | "senior_lecturer"
                    | "lecturer"
                    | "participant"
                    | "client"
                    | "guest"
            )
        })
    {
        return Err(BAD);
    }
    v.sort_unstable();
    v.dedup();
    Ok(v)
}
fn contains(v: &[String], name: &str) -> bool {
    v.iter().any(|s| s == name)
}
fn admin(v: &[String]) -> bool {
    contains(v, "admin") || contains(v, "owner")
}
fn privileged(v: &[String]) -> bool {
    admin(v) || contains(v, "management")
}
fn fixed(v: &[String]) -> Vec<&str> {
    v.iter()
        .map(String::as_str)
        .filter(|r| {
            !matches!(
                *r,
                "admin" | "management" | "lecturer" | "participant" | "client"
            )
        })
        .collect()
}
async fn membership(
    db: &mut PgConnection,
    user: &str,
    org: Option<&str>,
    a: &PgRow,
    active: bool,
    first: bool,
) -> Result<()> {
    if org.is_none() && !first {
        return Ok(());
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('client-membership:'||$1,0))")
        .bind(user)
        .execute(&mut *db)
        .await?;
    if let Some(key) = org {
        if !active {
            return Err(BAD);
        }
        if !flag(a,"companies")?&&sqlx::query("select permission from private.reader_grants where permission='finance.gross.read'").fetch_optional(&mut *db).await?.is_none(){return Err(DENIED)}
        sqlx::query(
            "select id from private.grant_edit_companies where id=$1::text::uuid for share",
        )
        .bind(key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
        let exists=sqlx::query("select user_id from private.grant_edit_memberships where organisation_id=$1::text::uuid for update")
 .bind(key).fetch_optional(&mut *db).await?.is_some();
        if exists {
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_GRANT_EDIT_MEMBERSHIPS)
 .bind(key).fetch_one(&mut *db).await?;
        } else {
            sqlx::query(
                crate::invoice_repository::business_activity::CREATED_GRANT_EDIT_MEMBERSHIPS,
            )
            .bind(user)
            .bind(key)
            .execute(&mut *db)
            .await?;
        }
        audit(
            db,
            user,
            "client.membership_added",
            json!({"organisation_id":key}),
        )
        .await?;
    } else {
        sqlx::query("select m.user_id from private.grant_edit_memberships m join private.grant_edit_companies c on c.id=m.organisation_id where m.removed_at is null order by c.id limit 1 for share of m,c")
 .fetch_optional(db).await?.ok_or(BAD)?;
    }
    Ok(())
}
pub(super) async fn apply(db: &mut PgConnection, p: Apply) -> Result<Value> {
    let user = id(&p.p_user_id)?;
    let org = p.p_organisation_id.as_deref().map(id).transpose()?;
    let placement = p
        .p_participant_organisation_id
        .as_deref()
        .map(id)
        .transpose()?;
    let class = p.p_participant_class_id.as_deref().map(id).transpose()?;
    let roles = normalize(p.p_roles)?;
    let expected = normalize(p.p_expected_roles)?;
    if roles.is_empty()
        || org.is_some() && !contains(&roles, "client")
        || placement.is_some() && !contains(&roles, "participant")
        || class.is_some() && placement.is_none()
    {
        return Err(BAD);
    }
    let actor = actor(db, Some(&user), true, true).await?;
    let own = text(&actor, "id")? == user;
    if !flag(&actor, "roles")? || placement.is_some() && (own || !flag(&actor, "courses")?) {
        return Err(DENIED);
    }
    let profile =
        sqlx::query("select active,luminovia_user_id from private.grant_edit_profiles for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let before = sqlx::query_scalar::<_, String>(
        "select role::text from private.grant_edit_roles order by role",
    )
    .fetch_all(&mut *db)
    .await?;
    if own {
        if !admin(&before) || fixed(&roles) != fixed(&before) {
            return Err(DENIED);
        }
        if contains(&before,"lecturer")&&!contains(&roles,"lecturer")&&!contains(&roles,"senior_lecturer")&&
 sqlx::query("select claim_id from private.grant_edit_slots where ends_at>$1::text::timestamptz limit 1").bind(utc(Timestamp::now())).fetch_optional(&mut *db).await?.is_some(){return Err(BAD)}
    } else if !flag(&actor, "admin")?
        && (!flag(&actor, "management")? || privileged(&before) || privileged(&roles))
    {
        return Err(DENIED);
    }
    if before != expected {
        return Err(STALE);
    }
    if admin(&before) && !admin(&roles) {
        controls::protect_admin(db).await?
    }
    let active = flag(&profile, "active")?;
    membership(
        db,
        &user,
        org.as_deref(),
        &actor,
        active,
        contains(&roles, "client") && !contains(&before, "client"),
    )
    .await?;
    if roles != before {
        // The reviewed INSERT also presents retained roles to the BEFORE
        // guard, before ON CONFLICT decides which rows actually change.
        if contains(&roles, "admin") {
            role_admission::administrator(db, &user, role_admission::Channel::Account).await?;
        }
        if contains(&before, "client") && !contains(&roles, "client") {
            // The target profile remains locked until commit. Close every
            // active company link, including links to archived companies.
            sqlx::query(crate::invoice_repository::business_activity::REVOKE_CLIENT_MEMBERSHIPS)
                .bind(crate::invoice_repository::period::write_time())
                .execute(&mut *db)
                .await?;
        }
        audit(
            db,
            &user,
            "account.roles_changed",
            json!({"before":before,"after":roles}),
        )
        .await?;
        // Keep the initiator's permission snapshot stable when changing their own roles.
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_REPLACE_ROLES)
            .bind(&user)
            .bind(&roles)
            .execute(&mut *db)
            .await?;
    }
    if let Some(org) = placement {
        if !active {
            return Err(DENIED);
        }
        place(
            db,
            &user,
            &org,
            class.as_deref(),
            text(&profile, "luminovia_user_id")?,
        )
        .await?;
    }
    Ok(json!({"id":user,"roles":roles}))
}
const WINDOW: SignedDuration = SignedDuration::from_hours(14 * 24);
async fn is_pending(db: &mut PgConnection, at: Timestamp) -> Result<bool> {
    if let Some(sent)=sqlx::query_scalar::<_,String>("select created_at::text from private.grant_place_pending where status='sent' and requested_role='participant'").fetch_optional(&mut *db).await?{
 if stamp(&sent)?>at.checked_sub(WINDOW).map_err(|_|INVALID)?{return Ok(true)}
 }
    let expiry=sqlx::query_scalar::<_,String>("select expires_at::text from private.grant_place_links where id in(select link_request_id from private.grant_place_membership) and status='pending'")
 .fetch_optional(db).await?;
    Ok(expiry
        .as_deref()
        .map(stamp)
        .transpose()?
        .is_some_and(|t| t > at))
}
async fn place(
    db: &mut PgConnection,
    user: &str,
    org: &str,
    class: Option<&str>,
    code: &str,
) -> Result<()> {
    participants::lock_placement(db, org, user).await?;
    if let Some(k) = class {
        sqlx::query(
            "select id from private.grant_place_options where id=$1::text::uuid for key share",
        )
        .bind(k)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    }
    let row = sqlx::query(
        "select version,status,class_id::text from private.grant_place_membership for update",
    )
    .fetch_optional(&mut *db)
    .await?;
    let at = Timestamp::now();
    let next = row
        .as_ref()
        .map(|r| r.try_get::<i32, _>("version"))
        .transpose()?
        .unwrap_or(0)
        .checked_add(1)
        .ok_or(STALE)?;
    let status = row.as_ref().map(|r| text(r, "status")).transpose()?;
    if status == Some("active") || status == Some("pending") && is_pending(db, at).await? {
        if row
            .as_ref()
            .ok_or(INVALID)?
            .try_get::<Option<&str>, _>("class_id")?
            == class
        {
            return Ok(());
        }
        sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_GRANT_PLACE_MEMBERSHIP,
        )
        .bind(class)
        .bind(next)
        .fetch_one(&mut *db)
        .await?;
    } else {
        let expires = at.checked_add(WINDOW).map_err(|_| INVALID)?;
        let link=sqlx::query_scalar::<_,String>("insert into private.grant_place_links(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
 values($1::text::uuid,auth.uid(),$5::text::uuid,$2,$3::text::uuid,'pending',$4::text::timestamptz) returning id::text")
 .bind(org).bind(code).bind(user).bind(utc(expires)).bind(crate::invoice_repository::request_keys::fresh()?).fetch_one(&mut *db).await?;
        if row.is_some() {
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_GRANT_PLACE_MEMBERSHIP_2).bind(next).bind(class).bind(link).fetch_one(&mut *db).await?;
        } else {
            sqlx::query(
                crate::invoice_repository::business_activity::CREATED_GRANT_PLACE_MEMBERSHIP,
            )
            .bind(org)
            .bind(user)
            .bind(link)
            .bind(class)
            .execute(&mut *db)
            .await?;
        }
    }
    audit(
        db,
        org,
        "company.participant_placement_saved",
        json!({"user_id":user,"class_id":class}),
    )
    .await
}
