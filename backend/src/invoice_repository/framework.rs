//! Company contract readiness, date boundaries and decisions are evaluated in
//! Rust. No document path, digest or scan receipt is returned to the browser.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, no_arguments,
    parse_uuid_bytes,
    period::{bounded, stamp, utc},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};

mod commercial;
pub(super) mod evaluation;
mod feedback;
pub(super) mod invoice_cases;
pub(super) use invoice_cases::resolve;
mod lecturer;
mod reviews;
mod roster;
mod spending;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
const CLIENTS: &str = "/rest/v1/rpc/client_organisations";
const LIST: &str = "/rest/v1/rpc/organisation_contracts";
const REVIEW: &str = "/rest/v1/rpc/review_organisation_contract";
const CANDIDATES: &str = "/rest/v1/rpc/contract_registration_candidates";
const REGISTER: &str = "/rest/v1/rpc/register_executed_contract";
const REVIEWLIST: &str = "/rest/v1/rpc/reviewable_courses";
const REVIEWSUBMIT: &str = "/rest/v1/rpc/submit_course_review";
const REVIEWDELETE: &str = "/rest/v1/rpc/delete_course_review";
const REVIEWMODERATION: &str = "/rest/v1/rpc/moderate_course_review";
const EVALUATIONS: &str = "/rest/v1/rpc/course_evaluations";
const COMMENTS: &str = "/rest/v1/rpc/course_evaluation_comments";
const EVALUATE: &str = "/rest/v1/rpc/save_course_evaluation";
pub const FRAMEWORK_ROUTES: &[&str] = &[
    REVIEWLIST,
    REVIEWSUBMIT,
    REVIEWDELETE,
    REVIEWMODERATION,
    EVALUATIONS,
    COMMENTS,
    EVALUATE,
    CLIENTS,
    LIST,
    REVIEW,
    CANDIDATES,
    REGISTER,
    commercial::ACCESS,
    commercial::PEOPLE,
    commercial::CONTRACTS,
    commercial::STATUS,
    commercial::ACK,
    commercial::SPENDING,
    commercial::MONTHLY,
    commercial::REQUESTS,
    roster::LIST,
    invoice_cases::MINE,
    invoice_cases::QUEUE,
    invoice_cases::ASK,
    invoice_cases::CLOSE,
    roster::FEEDBACK,
    roster::REVIEWS,
    roster::CHANGE,
    roster::BLOCKS,
    roster::RESTRICT,
    roster::DECISIONS,
    roster::REJECTED,
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    p_organisation_id: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    p_organisation_id: String,
    p_document_id: String,
    p_approved: bool,
    p_valid_until: Option<String>,
}
enum Command {
    Case(invoice_cases::Request),
    Evaluate(evaluation::Save),
    Comments(evaluation::Comments),
    Evaluations(evaluation::Run),
    ReviewModeration(reviews::Moderate),
    ReviewDelete(reviews::Delete),
    ReviewSubmit(reviews::Submit),
    ReviewList,
    Roster(roster::Request),
    Directory(Option<Vec<String>>),
    Commercial(commercial::Request),
    List(Page),
    Review(Review),
    Candidates(lecturer::Candidate),
    Register(lecturer::Registration),
}
pub struct FrameworkRequest(Command);
impl FrameworkRequest {
    pub fn parse(path: &str, body: &[u8], query: Option<&str>) -> Option<Self> {
        Some(Self(match path {
            REVIEWLIST if query.is_none() => {
                if !body.is_empty() {
                    no_arguments(body)?
                }
                Command::ReviewList
            }
            REVIEWSUBMIT if query.is_none() => Command::ReviewSubmit(arguments(body)?),
            REVIEWDELETE if query.is_none() => Command::ReviewDelete(arguments(body)?),
            REVIEWMODERATION if query.is_none() => Command::ReviewModeration(arguments(body)?),
            EVALUATIONS if query.is_none() => Command::Evaluations(arguments(body)?),
            COMMENTS if query.is_none() => Command::Comments(arguments(body)?),
            EVALUATE if query.is_none() => Command::Evaluate(arguments(body)?),
            invoice_cases::MINE
            | invoice_cases::QUEUE
            | invoice_cases::ASK
            | invoice_cases::CLOSE => {
                Command::Case(invoice_cases::Request::parse(path, body, query)?)
            }
            CLIENTS => {
                if !body.is_empty() {
                    no_arguments(body)?;
                }
                let filter = if let Some(raw) = query {
                    let mut pairs = form_urlencoded::parse(raw.as_bytes());
                    let (key, value) = pairs.next()?;
                    if key != "id" || pairs.next().is_some() {
                        return None;
                    }
                    let list = value.strip_prefix("in.(")?.strip_suffix(')')?;
                    let mut ids = BTreeSet::new();
                    for key in list.split(',') {
                        parse_uuid_bytes(key).ok()?;
                        ids.insert(key.to_ascii_lowercase());
                        if ids.len() > 1000 {
                            return None;
                        }
                    }
                    Some(ids.into_iter().collect())
                } else {
                    None
                };
                Command::Directory(filter)
            }
            LIST if query.is_none() => Command::List(arguments(body)?),
            CANDIDATES if query.is_none() => Command::Candidates(arguments(body)?),
            REGISTER if query.is_none() => Command::Register(arguments(body)?),
            REVIEW if query.is_none() => Command::Review(arguments(body)?),
            _ if query.is_none() && roster::handles(path) => {
                Command::Roster(roster::Request::parse(path, body)?)
            }
            _ => Command::Commercial(commercial::Request::parse(path, body, query)?),
        }))
    }
}
fn today(zone: &str, at: Timestamp) -> Result<Date> {
    Ok(TimeZone::get(zone)
        .map_err(|_| ReadError::Invalid)?
        .to_datetime(at)
        .date())
}
fn accepted(row: &PgRow) -> Result<bool> {
    let receipt = row
        .try_get::<Option<&str>, _>("scanner_version")?
        .unwrap_or_default();
    Ok(receipt.starts_with("ClamAV ") || receipt == "Luminovia file format validation v1")
}
struct Decision<'a> {
    approved: bool,
    until: Option<&'a str>,
    active: bool,
}
fn decision(row: &PgRow, date: Date) -> Result<Decision<'_>> {
    let approved = row
        .try_get::<Option<bool>, _>("approved")?
        .unwrap_or(!row.try_get::<bool, _>("shared_with_company")?);
    let until = row.try_get::<Option<&str>, _>("valid_until")?;
    let through = until
        .map(str::parse::<Date>)
        .transpose()
        .map_err(|_| ReadError::Invalid)?;
    Ok(Decision {
        approved,
        until,
        active: approved && through.is_none_or(|d| d >= date),
    })
}
pub(super) async fn ready(db: &mut PgConnection, companies: &[String]) -> Result<BTreeSet<String>> {
    if companies.is_empty() {
        return Ok(BTreeSet::new());
    }
    let rows=bounded(sqlx::query("select f.organisation_id::text,c.time_zone,f.shared_with_company,f.scanner_version,f.approved,f.valid_until::text
        from private.framework_status f join private.framework_companies c on f.organisation_id=c.id
        where f.organisation_id=any($1::text[]::uuid[]) limit $2").bind(companies).bind(LIMIT).fetch_all(db).await?)?;
    let at = Timestamp::now();
    let mut dates = BTreeMap::new();
    let mut ready = BTreeSet::new();
    for row in rows {
        if !accepted(&row)? {
            continue;
        }
        let key: &str = row.try_get("organisation_id")?;
        if ready.contains(key) {
            continue;
        }
        let zone: &str = row.try_get("time_zone")?;
        let date = if let Some(d) = dates.get(zone) {
            *d
        } else {
            let d = today(zone, at)?;
            dates.insert(zone.to_owned(), d);
            d
        };
        if decision(&row, date)?.active {
            ready.insert(key.to_owned());
        }
    }
    Ok(ready)
}
async fn directory(db: &mut PgConnection, filter: Option<Vec<String>>) -> Result<Value> {
    let rows=bounded(sqlx::query_as::<_,(String,String)>("select id::text,name from private.framework_companies
        where listed and ($1::text[] is null or id=any($1::text[]::uuid[])) order by name,id limit $2")
        .bind(filter).bind(LIMIT).fetch_all(&mut *db).await?)?;
    let ids = rows.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
    let active = ready(db, &ids).await?;
    Ok(Value::Array(rows.into_iter().map(|(id,name)|json!({"id":id,"name":name,"has_framework_contract":active.contains(&id)})).collect()))
}
async fn dossier(db: &mut PgConnection, id: &str) -> Result<(String, bool)> {
    parse_uuid_bytes(id).map_err(|_| BAD)?;
    sqlx::query_as("select time_zone,reviewer from private.framework_companies where id=$1::text::uuid and dossier")
        .bind(id).fetch_optional(db).await?.ok_or(DENIED)
}
async fn list(db: &mut PgConnection, args: Page) -> Result<Value> {
    let (zone, reviewer) = dossier(db, &args.p_organisation_id).await?;
    let day = today(&zone, Timestamp::now())?;
    let (mut cursor, mut last) = match (args.p_before_at, args.p_before_id) {
        (Some(at), Some(id)) => {
            parse_uuid_bytes(&id).map_err(|_| BAD)?;
            (
                Some(utc(at.parse::<Timestamp>().map_err(|_| BAD)?)),
                Some(id),
            )
        }
        (None, None) => (None, None),
        _ => return Err(BAD),
    };
    let mut items = Vec::new();
    loop {
        let rows=sqlx::query("select id::text,original_name,created_at::text,shared_with_company,scanner_version,approved,valid_until::text
            from private.framework_files where organisation_id=$1::text::uuid and
            ($2::text is null or (created_at,id)<($2::text::timestamptz,$3::text::uuid))
            order by framework_files.created_at desc,framework_files.id desc limit 64")
            .bind(&args.p_organisation_id).bind(&cursor).bind(&last).fetch_all(&mut *db).await?;
        let full = rows.len() == 64;
        for row in rows {
            let created = utc(stamp(row.try_get("created_at")?)?);
            let id: String = row.try_get("id")?;
            cursor = Some(created.clone());
            last = Some(id.clone());
            if !accepted(&row)? {
                continue;
            }
            if items.len() == 30 {
                return Ok(json!({"items":items,"has_more":true,"can_review":reviewer}));
            }
            let d = decision(&row, day)?;
            items.push(json!({"id":id,"file_name":row.try_get::<&str,_>("original_name")?,"created_at":created,
                "approved":d.approved,"valid_until":d.until,"active":d.active}));
        }
        if !full {
            break;
        }
    }
    Ok(json!({"items":items,"has_more":false,"can_review":reviewer}))
}
async fn review(db: &mut PgConnection, args: Review) -> Result<Value> {
    if !dossier(db, &args.p_organisation_id).await?.1 {
        return Err(DENIED);
    }
    let doc = &args.p_document_id;
    parse_uuid_bytes(doc).map_err(|_| BAD)?;
    let until = args.p_valid_until.as_deref();
    if let Some(raw) = until
        && (!args.p_approved || raw.parse::<Date>().map_err(|_| BAD)?.to_string() != raw)
    {
        return Err(BAD);
    }
    let row = sqlx::query(
        "select scanner_version,approved,valid_until::text from private.framework_files
        where organisation_id=$1::text::uuid and id=$2::text::uuid",
    )
    .bind(&args.p_organisation_id)
    .bind(doc)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if !accepted(&row)? {
        return Err(DENIED);
    }
    let previous = row.try_get::<Option<bool>, _>("approved")?;
    if previous == Some(args.p_approved) && row.try_get::<Option<&str>, _>("valid_until")? == until
    {
        return Ok(Value::Null);
    }
    let query = if previous.is_some() {
        "update private.framework_decisions set approved=$2,valid_until=$3::text::date where document_id=$1::text::uuid"
    } else {
        "insert into private.framework_decisions(document_id,approved,valid_until) values($1::text::uuid,$2,$3::text::date)"
    };
    let changed = sqlx::query(query)
        .bind(doc)
        .bind(args.p_approved)
        .bind(until)
        .execute(&mut *db)
        .await?;
    if changed.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    let details = json!({"organisation_id":args.p_organisation_id,"approved":args.p_approved,"valid_until":until});
    sqlx::query(
        "insert into private.framework_audit(actor_id,action,resource_id,details)
        values(auth.uid(),'organisation.contract_reviewed',$1::text::uuid,$2::text::jsonb)",
    )
    .bind(doc)
    .bind(details.to_string())
    .execute(db)
    .await?;
    Ok(Value::Null)
}
impl InvoiceRepository {
    pub async fn framework(
        &self,
        session: InvoiceSession,
        req: FrameworkRequest,
    ) -> Result<Vec<u8>> {
        let (path, write) = match &req.0 {
            Command::Evaluate(_) => ("/rpc/save_course_evaluation", true),
            Command::Comments(_) => ("/rpc/course_evaluation_comments", false),
            Command::Evaluations(_) => ("/rpc/course_evaluations", false),
            Command::ReviewModeration(_) => ("/rpc/moderate_course_review", true),
            Command::ReviewDelete(_) => ("/rpc/delete_course_review", true),
            Command::ReviewSubmit(_) => ("/rpc/submit_course_review", true),
            Command::ReviewList => ("/rpc/reviewable_courses", false),
            Command::Roster(request) => request.operation(),
            Command::Case(request) => request.operation(),
            Command::Commercial(request) => request.operation(),
            Command::Directory(_) => ("/rpc/client_organisations", false),
            Command::List(_) => ("/rpc/organisation_contracts", false),
            Command::Candidates(_) => ("/rpc/contract_registration_candidates", false),
            Command::Register(_) => ("/rpc/register_executed_contract", true),
            Command::Review(_) => ("/rpc/review_organisation_contract", true),
        };
        let mut tx = self.transaction(&session, false, path, write).await?;
        let output = match req.0 {
            Command::Evaluate(q) => evaluation::save(&mut tx, q).await?,
            Command::Comments(q) => evaluation::comments(&mut tx, q).await?,
            Command::Evaluations(q) => evaluation::list(&mut tx, q).await?,
            Command::ReviewModeration(q) => reviews::moderate(&mut tx, q).await?,
            Command::ReviewDelete(q) => reviews::delete(&mut tx, q).await?,
            Command::ReviewSubmit(q) => reviews::submit(&mut tx, q).await?,
            Command::ReviewList => reviews::list(&mut tx).await?,
            Command::Roster(request) => request.execute(&mut tx).await?,
            Command::Case(request) => request.execute(&mut tx).await?,
            Command::Commercial(request) => request.execute(&mut tx).await?,
            Command::Directory(filter) => directory(&mut tx, filter).await?,
            Command::List(args) => list(&mut tx, args).await?,
            Command::Candidates(input) => lecturer::candidates(&mut tx, input).await?,
            Command::Register(input) => lecturer::register(&mut tx, input).await?,
            Command::Review(args) => review(&mut tx, args).await?,
        };
        tx.commit().await?;
        serde_json::to_vec(&output).map_err(|_| ReadError::Invalid)
    }
}
