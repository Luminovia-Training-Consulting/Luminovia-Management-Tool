//! Company rosters, staff accounts and learner invitations. Keep all reads
//! in the same actor-bound transaction, including attendance and role facts.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::{Cursor, bounded, stamp, utc},
    records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

mod assignment;
mod changes;
mod courses;
mod links;
mod reference;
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
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Company {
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
#[serde(deny_unknown_fields)]
struct Page {
    p_organisation_id: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    p_limit: i64,
}
impl Page {
    fn cursor(self, max: i64) -> Result<Cursor> {
        Cursor::new(self.p_before_at, self.p_before_id, self.p_limit, max)
    }
}
fn uuid(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
async fn scope(db: &mut PgConnection, org: &str, user: Option<&str>) -> Result<()> {
    sqlx::query("select set_config('luminovia.participant_org',$1,true),set_config('luminovia.participant_user',$2,true)")
        .bind(uuid(org)?).bind(user.map(uuid).transpose()?.unwrap_or_default()).execute(db).await?;
    Ok(())
}
async fn target(db: &mut PgConnection, org: &str, user: &str) -> Result<()> {
    scope(db, org, Some(user)).await?;
    sqlx::query("select id from private.participant_target")
        .fetch_optional(db)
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
    let r=sqlx::query("select org::text,standard,platform,edition,enabled,activation from private.participant_access").fetch_optional(db).await?.ok_or(DENIED)?;
    let enabled = |k: &str| -> Result<bool> { Ok(r.try_get::<Option<bool>, _>(k)? == Some(true)) };
    let platform = r.try_get::<&str, _>("edition")? != "internal" || enabled("platform")?;
    Ok(
        json!({"organisation_id":r.try_get::<&str,_>("org")?,"premium_enabled":platform&&enabled("enabled")?&&enabled("activation")?,"standard_enabled":r.try_get::<bool,_>("standard")?}),
    )
}
async fn roster(db: &mut PgConnection, p: Company) -> Result<Value> {
    scope(db, &p.p_organisation_id, None).await?;
    sqlx::query("select org from private.participant_access where standard")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let rows=bounded(sqlx::query("select id::text,luminovia_user_id::text,display_name,joined_at::text,version,company_reference,class_id::text,class_name from private.participant_roster order by display_name,luminovia_user_id limit $1").bind(LIMIT).fetch_all(db).await?)?;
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
    let r =
        sqlx::query("select display_name,locale::text,time_zone from private.participant_profile")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    Ok(
        json!({"display_name":r.try_get::<&str,_>("display_name")?,"locale":r.try_get::<&str,_>("locale")?,"time_zone":r.try_get::<&str,_>("time_zone")?}),
    )
}
async fn employees(db: &mut PgConnection, p: Page) -> Result<Value> {
    scope(db, &p.p_organisation_id, None).await?;
    let (actor, admin, management): (String, bool, bool) =
        sqlx::query_as("select id::text,admin,management from private.participant_employer")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let c = p.cursor(50)?;
    let rows=sqlx::query("select user_id::text,display_name,email::text,active,created_at::text,senior from private.participant_employee e
        where $1::text is null or (e.created_at,e.user_id)<($1::text::timestamptz,$2::text::uuid)
        order by e.created_at desc,e.user_id desc limit $3")
        .bind(c.at).bind(c.key).bind(c.limit+1).fetch_all(db).await?;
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
