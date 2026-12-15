//! Company rosters, versioned restrictions and the 72-hour decision window.
use super::*;
use jiff::ToSpan;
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
#[serde(deny_unknown_fields)]
struct Organisation {
    p_organisation_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decisions {
    p_job_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rejected {
    p_job: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_organisation_id: String,
    p_lecturer_id: String,
    p_remove: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    p_organisation_id: String,
    #[serde(default)]
    p_search: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Restriction {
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
    let row=sqlx::query("select manager,client,edition,expires_at::text from private.roster_scope where id=$1::text::uuid")
        .bind(org).fetch_optional(db).await?.ok_or(DENIED)?;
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
    let rows=bounded(sqlx::query_as::<_,(String,String,bool)>("select p.id::text,p.display_name,m.lecturer_id is not null
        from private.roster_people p left join private.roster_members m on m.lecturer_id=p.id and m.organisation_id=$1::text::uuid
        where p.active and p.teacher and ($2 or m.lecturer_id is not null) order by p.display_name,p.id limit $3")
        .bind(org).bind(role.manager).bind(LIMIT).fetch_all(db).await?)?;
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
    sqlx::query(crate::admin_activity::ROSTER_AUDIT)
        .bind(event)
        .bind(id)
        .bind(details.to_string())
        .execute(db)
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
    let (query, event) = if input.p_remove {
        (
            crate::invoice_repository::business_activity::REVIEWED_DELETED_ROSTER_REMOVE,
            "company.lecturer_removed",
        )
    } else {
        let active = sqlx::query_as::<_, (bool, bool)>(
            "select active,teacher from private.roster_people where id=$1::text::uuid",
        )
        .bind(&person)
        .fetch_optional(&mut *db)
        .await?;
        if active != Some((true, true)) {
            return Err(BAD);
        }
        (
            crate::invoice_repository::business_activity::REVIEWED_CREATED_ROSTER_ADD,
            "company.lecturer_added",
        )
    };
    let changed = sqlx::query(query)
        .bind(&org)
        .bind(&person)
        .execute(&mut *db)
        .await?;
    if changed.rows_affected() == 1 {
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
    let rows=bounded(sqlx::query("select p.id::text,p.display_name,p.active,p.teacher,b.version,b.blocked,
        exists(select from private.roster_claims c where c.organisation_id=$1::text::uuid and c.lecturer_id=p.id) as previous
        from private.roster_people p left join private.roster_blocks b on b.lecturer_id=p.id and b.organisation_id=$1::text::uuid
        where $2::text is null or p.id=$2::text::uuid order by p.display_name,p.id limit $3")
        .bind(org).bind(id).bind(LIMIT).fetch_all(db).await?)?;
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
    let stmt = if expected == 0 {
        "insert into private.roster_restriction(organisation_id,lecturer_id,blocked,version) values($1::text::uuid,$2::text::uuid,$3,$4)"
    } else {
        "update private.roster_restriction set blocked=$3,version=$4 where organisation_id=$1::text::uuid and lecturer_id=$2::text::uuid and version=$5"
    };
    let mut query = sqlx::query(stmt)
        .bind(&org)
        .bind(&id)
        .bind(blocked)
        .bind(person.version);
    if expected != 0 {
        query = query.bind(expected)
    }
    if query.execute(&mut *db).await?.rows_affected() != 1 {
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
    sqlx::query("select id from private.roster_jobs where id=$1::text::uuid")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if rejected {
        let rows=bounded(sqlx::query_as::<_,(String,String,String)>("select lecturer_id::text,display_name,id::text from private.roster_claims
            where job_id=$1::text::uuid and decision='rejected' and rejection_released_at is null order by decided_at desc,id limit $2")
            .bind(id).bind(LIMIT).fetch_all(db).await?)?;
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
    let rows=bounded(sqlx::query("select c.id::text,c.lecturer_id::text,c.display_name,c.created_at::text,c.decision
        from private.roster_claims c where c.job_id=$1::text::uuid and c.status='confirmed' order by c.created_at,c.id limit $2")
        .bind(id).bind(LIMIT).fetch_all(&mut *db).await?)?;
    let claim_ids = rows
        .iter()
        .map(|r| r.try_get::<&str, _>("id"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if claim_ids.is_empty() {
        return Ok(Value::Array(Vec::new()));
    }
    let first=crate::invoice_repository::period::claim_starts(db,sqlx::query(
        "select claim_id::text,starts_at::text from private.roster_sessions where claim_id=any($1::text[]::uuid[])"
    ).bind(claim_ids)).await?;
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
