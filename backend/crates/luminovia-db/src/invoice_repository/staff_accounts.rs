//! Signed account directory and role administration. All role mutations enter
//! the checked writer with the current role set under its activation lock.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, catalogue, parse_uuid_bytes,
    records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
pub(crate) mod change;
mod dao;
pub use dao::account_membership_hooks;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 STAFF_ACCOUNTS_ROUTES,StaffAccountsRequest,staff_accounts;
 Catalog(Empty),"account_role_catalog",false,catalog;
 Directory(Search),"account_users",false,directory;
 Membership(change::Membership),"manage_client_organisation",true,change::membership;
 Set(change::Roles),"set_account_roles",true,change::roles;
 SetCompany(change::Company),"set_account_roles_with_organisation",true,change::company;
 SetParticipant(change::Participant),"set_roles_with_participant_company",true,change::participant;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
fn default_limit() -> i32 {
    50
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    #[serde(default)]
    p_search: String,
    #[serde(default = "default_limit")]
    p_limit: i32,
    #[serde(default)]
    p_offset: i32,
}
use super::role_authority::{ROLES, rank};
struct Actor {
    id: String,
    authority: u8,
    owner: bool,
    users: bool,
    grants: bool,
    memberships: bool,
    courses: bool,
}
impl Actor {
    async fn load(db: &mut PgConnection) -> Result<Self> {
        let r = crate::invoice_repository::projection_dao::staff_accounts_actor()
            .row_optional(db)
            .await?
            .ok_or(DENIED)?;
        Ok(Self {
            id: r.try_get("id")?,
            authority: if r.try_get("admin")? {
                3
            } else if r.try_get("management")? {
                2
            } else if r.try_get("ordinary")? {
                1
            } else {
                0
            },
            owner: r.try_get("owner")?,
            users: r.try_get("users")?,
            grants: r.try_get("roles")?,
            memberships: r.try_get("memberships")?,
            courses: r.try_get("courses")?,
        })
    }
    fn manages(&self, user: &str, roles: &[String]) -> bool {
        user != self.id
            && self.grants
            && (self.authority == 3
                || self.authority > roles.iter().map(|r| rank(r)).max().unwrap_or(0))
    }
    fn can_resend_setup(&self, user: &str, roles: &[String], pending: bool) -> bool {
        pending
            && self.users
            && self.authority >= 2
            && self.manages(user, roles)
            && !roles.is_empty()
            && roles
                .iter()
                .all(|role| (1..self.authority).contains(&rank(role)))
    }
}
async fn catalog(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let actor = Actor::load(db).await?;
    if !actor.users {
        return Err(DENIED);
    }
    let rows = crate::invoice_repository::projection_dao::staff_accounts_permissions()
        .record_all::<(String, String)>(db)
        .await?;
    let mut result = Vec::new();
    for role in ROLES {
        let permissions = rows
            .iter()
            .filter(|(r, _)| r == role)
            .map(|(_, p)| p)
            .collect::<Vec<_>>();
        let assignable = actor.grants && (actor.authority > rank(role) || actor.authority == 3);
        result.push(json!({"role":role,"assignable":assignable,"permissions":permissions}));
    }
    Ok(Value::Array(result))
}
fn reference(s: &str) -> bool {
    let mut parts = s.split('-');
    parts.next().is_some_and(|p| p.eq_ignore_ascii_case("LV"))
        && (0..5).all(|_| {
            parts
                .next()
                .is_some_and(|p| p.len() == 4 && p.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        && parts.next().is_none()
}
fn person(row: PgRow, roles: Vec<String>, a: &Actor) -> Result<Value> {
    let id: &str = row.try_get("id")?;

    let manages = a.manages(id, &roles);
    let email = row.try_get::<Option<&str>, _>("email")?;
    let active: bool = row.try_get("active")?;
    let setup_pending: bool = row.try_get("setup_pending")?;
    let email_confirmed_at = row
        .try_get::<Option<&str>, _>("email_confirmed_at")?
        .map(instant)
        .transpose()?;
    let last_sign_in_at = row
        .try_get::<Option<&str>, _>("last_sign_in_at")?
        .map(instant)
        .transpose()?;
    let invite_status = row.try_get::<Option<&str>, _>("invite_status")?;
    let invite_sent_at = row
        .try_get::<Option<&str>, _>("invite_sent_at")?
        .map(instant)
        .transpose()?;
    let can_resend_setup = email.is_some_and(|value| !value.trim().is_empty())
        && active
        && a.can_resend_setup(id, &roles, setup_pending);
    Ok(
        json!({"id":id,"luminovia_user_id":row.try_get::<Option<&str>,_>("luminovia_user_id")?,
 "display_name":row.try_get::<&str,_>("display_name")?,"active":active,
 "locale":row.try_get::<&str,_>("locale")?,"time_zone":row.try_get::<&str,_>("time_zone")?,
 "created_at":instant(row.try_get("created_at")?)?,"email":email,
 "email_confirmed_at":email_confirmed_at,"last_sign_in_at":last_sign_in_at,
 "invite_status":invite_status,"invite_sent_at":invite_sent_at,"setup_pending":setup_pending,
 "can_resend_setup":can_resend_setup,
 "can_assign_roles":manages,"can_change_active":manages,"roles":roles}),
    )
}
async fn directory(db: &mut PgConnection, p: Search) -> Result<Value> {
    let a = Actor::load(db).await?;
    if !a.users {
        return Err(DENIED);
    }
    if p.p_search.chars().count() > 120
        || p.p_search.contains('\0')
        || !(1..=100).contains(&p.p_limit)
        || !(0..=100000).contains(&p.p_offset)
    {
        return Err(BAD);
    }
    let search = p.p_search.trim_matches(' ');
    let folded = crate::invoice_repository::text_case::Case::term(db, search).await?;
    let user = parse_uuid_bytes(search).is_ok().then_some(search);
    let code = reference(search).then(|| search.to_ascii_uppercase());
    let (total, rows) = dao::directory(db, user, code, folded, p.p_limit, p.p_offset).await?;
    let items = rows
        .into_iter()
        .map(|(row, roles)| person(row, roles, &a))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"items":items,"total":total,"limit":p.p_limit,"offset":p.p_offset}))
}

#[test]
fn setup_requires_an_unfinished_subordinate_account_and_current_grants() {
    let mut actor = Actor {
        id: "staff".into(),
        authority: 2,
        owner: false,
        users: true,
        grants: true,
        memberships: false,
        courses: false,
    };
    let roles = ["client".to_owned(), "lecturer".to_owned()];
    assert!(actor.can_resend_setup("company", &roles, true));
    assert!(!actor.can_resend_setup("company", &roles, false));
    assert!(!actor.can_resend_setup("staff", &roles, true));
    assert!(!actor.can_resend_setup("peer", &["management".into()], true));
    actor.authority = 3;
    assert!(actor.can_resend_setup("company", &["client".into()], true));
    assert!(!actor.can_resend_setup("peer", &["client".into(), "admin".into()], true));
    assert!(!actor.can_resend_setup("owner", &["owner".into()], true));
    assert!(!actor.can_resend_setup("unknown", &[], true));
    actor.grants = false;
    assert!(!actor.can_resend_setup("company", &roles, true));
    actor.grants = true;
    actor.users = false;
    assert!(!actor.can_resend_setup("company", &roles, true));
}
