//! Signed account directory and role administration. All role mutations enter
//! the checked writer with the current role set under its activation lock.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, catalogue, parse_uuid_bytes,
    records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod change;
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
const ROLES: [&str; 7] = [
    "admin",
    "client",
    "guest",
    "lecturer",
    "management",
    "participant",
    "senior_lecturer",
];
fn rank(role: &str) -> u8 {
    match role {
        "admin" => 3,
        "management" => 2,
        r if ROLES.contains(&r) => 1,
        _ => 0,
    }
}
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
        let r=sqlx::query("select id::text,admin,management,owner,ordinary,users,roles,memberships,courses from private.staff_accounts_actor").fetch_optional(db).await?.ok_or(DENIED)?;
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
}
async fn catalog(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let actor = Actor::load(db).await?;
    if !actor.users {
        return Err(DENIED);
    }
    let rows=sqlx::query_as::<_,(String,String)>("select role::text,permission::text from private.staff_accounts_permissions order by role,permission").fetch_all(db).await?;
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
fn person(row: PgRow, a: &Actor) -> Result<Value> {
    let id: &str = row.try_get("id")?;
    let roles: Vec<String> = row.try_get("roles")?;
    let manages = a.manages(id, &roles);
    Ok(
        json!({"id":id,"luminovia_user_id":row.try_get::<Option<&str>,_>("luminovia_user_id")?,
 "display_name":row.try_get::<&str,_>("display_name")?,"active":row.try_get::<bool,_>("active")?,
 "locale":row.try_get::<&str,_>("locale")?,"time_zone":row.try_get::<&str,_>("time_zone")?,
 "created_at":instant(row.try_get("created_at")?)?,"email":row.try_get::<Option<&str>,_>("email")?,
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
    let user = parse_uuid_bytes(search).is_ok().then_some(search);
    let code = reference(search).then(|| search.to_ascii_uppercase());
    // Stream only a marker for each match. Profile fields stay limited to the requested page.
    macro_rules! matching {
        ($columns:literal, $page:literal) => {
            concat!("select ", $columns, " from private.staff_accounts_people p
               where p.id=$1::text::uuid or p.luminovia_user_id=$2
               or ($1::text is null and $2::text is null and
               (position(lower($3) in lower(p.display_name))>0 or position(lower($3) in lower(coalesce(p.email,'')))>0)) ", $page)
        };
    }
    let mut total = 0_i64;
    let mut matches = sqlx::query(matching!("1", ""))
        .bind(user)
        .bind(&code)
        .bind(search)
        .fetch(&mut *db);
    while let Some(row) = std::future::poll_fn(|cx| matches.as_mut().poll_next(cx)).await {
        row?;
        total += 1;
    }
    drop(matches);
    let rows=sqlx::query(matching!("p.id::text,p.luminovia_user_id,p.active,p.display_name,p.locale,p.time_zone,p.created_at::text,p.email,
       array(select r.role::text from private.staff_accounts_roles r where r.user_id=p.id order by r.role) roles",
       "order by p.display_name,p.id limit $4 offset $5"))
      .bind(user).bind(code).bind(search).bind(p.p_limit).bind(p.p_offset).fetch_all(db).await?;
    let items = rows
        .into_iter()
        .map(|row| person(row, &a))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"items":items,"total":total,"limit":p.p_limit,"offset":p.p_offset}))
}
