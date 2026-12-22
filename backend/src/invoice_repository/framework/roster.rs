//! Company rosters, versioned restrictions and the 72-hour decision window.
use super::*;
use jiff::ToSpan;
mod wire_read_dao;
pub(super) const FEEDBACK: &str = "/rest/v1/rpc/company_lecturer_feedback";
pub(super) const REVIEWS: &str = "/rest/v1/rpc/lecturer_reviews";
pub(super) const LIST: &str = "/rest/v1/rpc/company_lecturer_roster";
pub(super) const CHANGE: &str = "/rest/v1/rpc/set_company_lecturer";
pub(super) const BLOCKS: &str = "/rest/v1/rpc/company_lecturer_blocks";
pub(super) const RESTRICT: &str = "/rest/v1/rpc/set_company_lecturer_block";
pub(super) const DECISIONS: &str = "/rest/v1/rpc/company_lecturer_decisions";
pub(super) const REJECTED: &str = "/rest/v1/rpc/company_rejected_lecturers";
pub(super) fn handles(path: &str) -> bool {
    matches!(
        path,
        FEEDBACK | REVIEWS | LIST | CHANGE | BLOCKS | RESTRICT | DECISIONS | REJECTED
    )
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CompanyLecturerRosterInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Organisation {
    p_organisation_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CompanyLecturerDecisionsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Decisions {
    p_job_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CompanyRejectedLecturersInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Rejected {
    p_job: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCompanyLecturerInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    p_organisation_id: String,
    p_lecturer_id: String,
    p_remove: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CompanyLecturerBlocksInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_organisation_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCompanyLecturerBlockInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Restriction {
    p_organisation_id: String,
    p_lecturer_id: String,
    p_blocked: bool,
    p_expected_version: i32,
}

pub(super) enum Request {
    Feedback(feedback::Query),
    Reviews(feedback::Profile),
    List(String),
    Change(Change),
    Blocks(Search),
    Restrict(Restriction),
    Decisions(String),
    Rejected(String),
}
impl Request {
    pub(super) fn parse(path: &str, body: &[u8]) -> Option<Self> {
        Some(match path {
            FEEDBACK => Self::Feedback(arguments(body)?),
            REVIEWS => Self::Reviews(arguments(body)?),
            LIST => Self::List(arguments::<Organisation>(body)?.p_organisation_id),
            CHANGE => Self::Change(arguments(body)?),
            BLOCKS => Self::Blocks(arguments(body)?),
            RESTRICT => Self::Restrict(arguments(body)?),
            DECISIONS => Self::Decisions(arguments::<Decisions>(body)?.p_job_id),
            REJECTED => Self::Rejected(arguments::<Rejected>(body)?.p_job),
            _ => return None,
        })
    }
    pub(super) fn operation(&self) -> (&'static str, bool) {
        match self {
            Self::Feedback(_) => ("/rpc/company_lecturer_feedback", false),
            Self::Reviews(_) => ("/rpc/lecturer_reviews", false),
            Self::List(_) => ("/rpc/company_lecturer_roster", false),
            Self::Change(_) => ("/rpc/set_company_lecturer", true),
            Self::Blocks(_) => ("/rpc/company_lecturer_blocks", false),
            Self::Restrict(_) => ("/rpc/set_company_lecturer_block", true),
            Self::Decisions(_) => ("/rpc/company_lecturer_decisions", false),
            Self::Rejected(_) => ("/rpc/company_rejected_lecturers", false),
        }
    }
    pub(super) async fn execute(self, db: &mut PgConnection) -> Result<Value> {
        match self {
            Self::Feedback(q) => feedback::company(db, q).await,
            Self::Reviews(q) => feedback::reviews(db, q).await,
            Self::List(org) => list_people(db, &key(org)?).await,
            Self::Change(input) => change(db, input).await,
            Self::Blocks(input) => blocks(db, input).await,
            Self::Restrict(input) => restrict(db, input).await,
            Self::Decisions(job) => decisions(db, &key(job)?, false).await,
            Self::Rejected(job) => decisions(db, &key(job)?, true).await,
        }
    }
}
fn key(id: String) -> Result<String> {
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    Ok(id.to_ascii_lowercase())
}

struct Access {
    manager: bool,
    client: bool,
    writable: bool,
}
async fn access(db: &mut PgConnection, org: &str) -> Result<Access> {
    let row = crate::invoice_repository::projection_dao::roster_scope_for_id(org)
        .row_optional(db)
        .await?
        .ok_or(DENIED)?;
    let internal = row.try_get::<&str, _>("edition")? == "internal";
    Ok(Access {
        manager: row.try_get("manager")?,
        client: row.try_get("client")?,
        writable: internal
            || row
                .try_get::<Option<&str>, _>("expires_at")?
                .map(stamp)
                .transpose()?
                .is_some_and(|t| t > Timestamp::now()),
    })
}
async fn list_people(db: &mut PgConnection, org: &str) -> Result<Value> {
    let role = access(db, org).await?;
    let rows = bounded(roster_dao::people(db, org, role.manager).await?)?;
    let mut members = Vec::new();
    let mut candidates = Vec::new();
    for (id, name, member) in rows {
        let people = if member {
            &mut members
        } else {
            &mut candidates
        };
        people.push(json!({"id":id,"display_name":name}));
    }
    Ok(json!({"members":members,"candidates":candidates,"can_add":role.manager}))
}
async fn record(db: &mut PgConnection, id: &str, event: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::ROSTER_AUDIT
        .record(db, event, id, &details)
        .await?;
    Ok(())
}
async fn change(db: &mut PgConnection, input: Change) -> Result<Value> {
    let org = key(input.p_organisation_id)?;
    let person = key(input.p_lecturer_id)?;
    let role = access(db, &org).await?;
    if !(role.manager || (role.client && input.p_remove)) {
        return Err(DENIED);
    }
    let event = if input.p_remove {
        "company.lecturer_removed"
    } else {
        let active = crate::invoice_repository::projection_dao::roster_people_for_id(&person)
            .record_optional::<(bool, bool)>(&mut *db)
            .await?;
        if active != Some((true, true)) {
            return Err(BAD);
        }
        "company.lecturer_added"
    };
    if roster_dao::change(db, &org, &person, input.p_remove).await? {
        record(db, &org, event, json!({"lecturer_id":person})).await?
    }
    Ok(Value::Null)
}
struct Person {
    id: String,
    name: String,
    blocked: bool,
    version: i32,
    eligible: bool,
}
impl Person {
    fn render(&self) -> Value {
        json!({"lecturer_id":self.id,"display_name":self.name,"blocked":self.blocked,"version":self.version})
    }
}
async fn directory(
    db: &mut PgConnection,
    org: &str,
    role: &Access,
    id: Option<&str>,
) -> Result<Vec<Person>> {
    if !role.client && !role.manager {
        return Err(DENIED);
    }
    let rows = bounded(roster_dao::directory(db, org, id).await?)?;
    rows.into_iter()
        .map(|r| {
            Ok(Person {
                id: r.try_get("id")?,
                name: r.try_get("display_name")?,
                blocked: r.try_get::<Option<bool>, _>("blocked")?.unwrap_or(false),
                version: r.try_get::<Option<i32>, _>("version")?.unwrap_or(0),
                eligible: r.try_get::<bool, _>("active")?
                    && r.try_get::<bool, _>("teacher")?
                    && (role.manager || r.try_get("previous")?),
            })
        })
        .collect()
}
async fn blocks(db: &mut PgConnection, input: Search) -> Result<Value> {
    let org = key(input.p_organisation_id)?;
    if input.p_search.chars().count() > 120 {
        return Err(BAD);
    }
    let search = input.p_search.trim().to_lowercase();
    let role = access(db, &org).await?;
    let mut rows = directory(db, &org, &role, None).await?;
    rows.retain(|p| (p.blocked || p.eligible) && p.name.to_lowercase().contains(&search));
    rows.sort_by_key(|p| !p.blocked);
    let list = rows.iter().take(40).map(Person::render).collect::<Vec<_>>();
    Ok(json!({"organisation_id":org,"can_write":role.writable,"rows":list,"more":rows.len()>40}))
}
async fn restrict(db: &mut PgConnection, input: Restriction) -> Result<Value> {
    let org = key(input.p_organisation_id)?;
    let id = key(input.p_lecturer_id)?;
    let expected = input.p_expected_version;
    if expected < 0 {
        return Err(BAD);
    }
    let role = access(db, &org).await?;
    if !role.writable {
        return Err(DENIED);
    }
    let mut person = directory(db, &org, &role, Some(&id))
        .await?
        .pop()
        .ok_or(DENIED)?;
    let blocked = input.p_blocked;
    if !(person.eligible || person.blocked || (person.version > 0 && !blocked)) {
        return Err(DENIED);
    }
    if person.version != expected {
        if expected.checked_add(1) == Some(person.version) && person.blocked == blocked {
            return Ok(person.render());
        }
        return Err(ReadError::Conflict);
    }
    if person.blocked == blocked {
        return Ok(person.render());
    }
    person.blocked = blocked;
    person.version = expected.checked_add(1).ok_or(BAD)?;
    if !roster_dao::restrict(db, &org, &id, blocked, person.version, expected).await? {
        return Err(ReadError::Conflict);
    }
    record(
        db,
        &id,
        if blocked {
            "company.lecturer_blocked"
        } else {
            "company.lecturer_unblocked"
        },
        json!({"organisation_id":org,"version":person.version}),
    )
    .await?;
    Ok(person.render())
}
async fn decisions(db: &mut PgConnection, id: &str, rejected: bool) -> Result<Value> {
    crate::invoice_repository::row_dao::roster_jobs(id)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if rejected {
        let rows = bounded(wire_read_dao::rejected(db, id).await?)?;
        let mut seen = BTreeSet::new();
        let latest = rows
            .into_iter()
            .filter_map(|(person, name, claim)| seen.insert(person).then_some((name, claim)))
            .collect::<BTreeSet<_>>();
        return Ok(Value::Array(
            latest
                .into_iter()
                .map(|(name, claim)| json!({"claim_id":claim,"lecturer_name":name}))
                .collect(),
        ));
    }
    let rows = bounded(wire_read_dao::confirmed(db, id).await?)?;
    let claim_ids = rows
        .iter()
        .map(|r| r.try_get::<&str, _>("id"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if claim_ids.is_empty() {
        return Ok(Value::Array(Vec::new()));
    }
    let first = roster_dao::first(db, &claim_ids).await?;
    let now = Timestamp::now();
    let mut list = Vec::with_capacity(rows.len());
    for r in rows {
        let deadline = stamp(r.try_get("created_at")?)?
            .checked_add(72.hours())
            .map_err(|_| ReadError::Invalid)?;
        let state = r
            .try_get::<Option<&str>, _>("decision")?
            .unwrap_or(if deadline <= now {
                "auto_accepted"
            } else {
                "pending"
            });
        let claim_id: &str = r.try_get("id")?;
        let can_reject = first.get(claim_id).map(|t| *t > now);
        list.push(json!({"claim_id":r.try_get::<&str,_>("id")?,"lecturer_id":r.try_get::<&str,_>("lecturer_id")?,
            "lecturer_name":r.try_get::<&str,_>("display_name")?,"status":state,"deadline":utc(deadline),"can_reject":can_reject}));
    }
    Ok(Value::Array(list))
}
