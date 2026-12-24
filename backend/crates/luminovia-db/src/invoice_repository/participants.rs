//! Company rosters, staff accounts and learner invitations. Keep all reads
//! in the same actor-bound transaction, including attendance and role facts.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments,
    period::{Cursor, bounded, stamp, utc},
    records::instant,
};
use luminovia_domain::identifiers::uuid_lower;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

pub(crate) mod assignment;
mod dao;
pub use dao::participant_membership_hooks;
pub(crate) mod changes;
pub(crate) mod courses;
pub(crate) mod links;
pub(crate) mod reference;
mod timeline;
pub(crate) use assignment::{MembershipSource, membership_state, preserve_origin};

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const BAD: ReadError = ReadError::BadRequest;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

super::api_routes::api_routes! {
 PARTICIPANTS_ROUTES,ParticipantsRequest,participants;
 Access(Company),"company_participant_access",false,access;
 Roster(Company),"company_participants",false,roster;
 Employee(Page),"company_employee_accounts",false,employees;
 History(Page),"company_participant_history",false,timeline::history;
 Profile(Person),"company_participant_profile",false,profile;
 Invitations(Empty),"my_company_participant_invitations",false,timeline::invitations;
 Overview(courses::Overview),"company_participant_overview",false,courses::overview;
 Assignable(courses::Search),"company_participant_assignable_courses",false,courses::available;
 Reference(reference::Input),"set_company_participant_reference",true,reference::save;
Save(changes::Profile),"save_company_participant_profile",true,changes::save;
 Class(changes::Class),"set_company_participant_class",true,changes::class;
 Link(links::Link),"request_company_participant_link",true,links::link;
 Accept(links::Accept),"accept_company_participant_invitation",true,links::accept;
 Remove(links::Remove),"remove_company_participant",true,links::remove;
 Assign(assignment::Selection),"assign_company_participant_courses",true,assignment::assign;
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ParticipantsEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ParticipantsCompanyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Company {
    p_organisation_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Person {
    p_organisation_id: String,
    p_user_id: String,
}
fn default_limit() -> i64 {
    25
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CompanyEmployeeAccountsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_organisation_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
impl Page {
    fn cursor(self, max: i64) -> Result<Cursor> {
        Cursor::new(self.p_before_at, self.p_before_id, self.p_limit, max)
    }
}
fn uuid(s: &str) -> Result<String> {
    uuid_lower(s).map_err(|_| BAD)
}
async fn scope(db: &mut PgConnection, org: &str, user: Option<&str>) -> Result<()> {
    local_context!(db,
        "participant_org" => uuid(org)?,
        "participant_user" => user.map(uuid).transpose()?.unwrap_or_default(),
    )
    .await?;
    Ok(())
}
async fn target(db: &mut PgConnection, org: &str, user: &str) -> Result<()> {
    scope(db, org, Some(user)).await?;
    crate::invoice_repository::row_dao::participant_target()
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
fn page(mut items: Vec<Value>, limit: i64) -> Value {
    let more = items.len() > limit as usize;
    items.truncate(limit as usize);
    json!({"items":items,"has_more":more})
}
async fn access(db: &mut PgConnection, p: Company) -> Result<Value> {
    scope(db, &p.p_organisation_id, None).await?;
    let r = crate::invoice_repository::projection_dao::participant_access()
        .row_optional(db)
        .await?
        .ok_or(DENIED)?;
    let enabled = |k: &str| -> Result<bool> { Ok(r.try_get::<Option<bool>, _>(k)? == Some(true)) };
    let platform = r.try_get::<&str, _>("edition")? != "internal" || enabled("platform")?;
    Ok(
        json!({"organisation_id":r.try_get::<&str,_>("org")?,"premium_enabled":platform&&enabled("enabled")?&&enabled("activation")?,"standard_enabled":r.try_get::<bool,_>("standard")?}),
    )
}
async fn roster(db: &mut PgConnection, p: Company) -> Result<Value> {
    scope(db, &p.p_organisation_id, None).await?;
    if !dao::standard(db).await? {
        return Err(DENIED);
    }
    let rows = bounded(
        crate::invoice_repository::projection_dao::participant_roster_bounded()
            .row_all(db)
            .await?,
    )?;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        items.push(json!({"user_id":r.try_get::<&str,_>("id")?,"luminovia_user_id":r.try_get::<&str,_>("luminovia_user_id")?,
            "display_name":r.try_get::<&str,_>("display_name")?,"joined_at":instant(r.try_get("joined_at")?)?,
            "version":r.try_get::<i32,_>("version")?,"company_reference":r.try_get::<Option<&str>,_>("company_reference")?,
            "class_id":r.try_get::<Option<&str>,_>("class_id")?,"class_name":r.try_get::<Option<&str>,_>("class_name")?}));
    }
    Ok(Value::Array(items))
}
async fn profile(db: &mut PgConnection, p: Person) -> Result<Value> {
    scope(db, &p.p_organisation_id, Some(&p.p_user_id)).await?;
    let r = crate::invoice_repository::projection_dao::participant_profile()
        .row_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(
        json!({"display_name":r.try_get::<&str,_>("display_name")?,"locale":r.try_get::<&str,_>("locale")?,"time_zone":r.try_get::<&str,_>("time_zone")?}),
    )
}
async fn employees(db: &mut PgConnection, p: Page) -> Result<Value> {
    scope(db, &p.p_organisation_id, None).await?;
    let (actor, admin, management): (String, bool, bool) =
        crate::invoice_repository::projection_dao::participant_employer()
            .record_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let c = p.cursor(50)?;
    let rows = dao::employees(db, &c).await?;
    let mut items = Vec::new();
    for r in rows {
        let user = r.try_get::<&str, _>("user_id")?;
        let manageable =
            actor != user && (admin || (management && !r.try_get::<bool, _>("senior")?));
        items.push(json!({"id":user,"display_name":r.try_get::<&str,_>("display_name")?,"email":r.try_get::<Option<&str>,_>("email")?,
            "active":r.try_get::<bool,_>("active")?,"added_at":instant(r.try_get("created_at")?)?,"can_manage":manageable}));
    }
    Ok(page(items, c.limit))
}
/// Caller already owns the target account lock. Reuse the participant
/// membership and company lock order when granting a role and a class.
pub(super) async fn lock_placement(db: &mut PgConnection, org: &str, user: &str) -> Result<()> {
    scope(db, org, Some(user)).await?;
    changes::membership_lock(db, user).await?;
    if !changes::company_lock(db).await? {
        return Err(DENIED);
    }
    Ok(())
}
