//! Disposable optional-registry harness. Never linked into the application.
mod access_dao;
mod document_dao;
mod receipt_dao;
mod schema;
mod session;
mod write_dao;
use luminovia_backend::identifiers::canonical_uuid;
use sea_query::{ExprTrait, Func, PostgresQueryBuilder, Query};
use serde::Deserialize;
use serde_json::{Value, json};
use session::Session;
use std::io::Read;
type Statement = (String, sea_query::Values);
type Result<T> = std::result::Result<T, &'static str>;
const DENIED: &str = "42501";
const INVALID: &str = "22023";

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Schema,
    Attach(Attachment),
    Receipt(receipt_dao::Receipt),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Attachment {
    container: String,
    database: String,
    actor: String,
    enquiry: String,
    version: String,
    request: String,
    expected: i32,
    label: String,
    tag: String,
    hold: bool,
}
fn permitted(db: &mut Session) -> Result<()> {
    if db.one(access_dao::permission())? == "t" {
        Ok(())
    } else {
        Err(DENIED)
    }
}
fn record(text: &str) -> Result<Value> {
    serde_json::from_str(text).map_err(|_| DENIED)
}
fn clean(doc: &Value, v: &Value, r: &Attachment, id: &str) -> bool {
    doc["id"] == id
        && doc["current_version_id"] == r.version
        && doc["owner_id"] == r.actor
        && doc["uploaded_by"] == r.actor
        && doc["scope"] == "personal"
        && doc["kind"] == "material"
        && doc["status"] == "clean"
        && doc.get("deleted_at") == Some(&Value::Null)
        && v["id"] == r.version
        && v["document_id"] == id
        && v["uploaded_by"] == r.actor
        && v["status"] == "clean"
        && v["sha256"].is_string()
        && v["version"] == 1
}
fn attach(r: Attachment) -> Result<String> {
    if ![&r.actor, &r.enquiry, &r.version, &r.request]
        .iter()
        .all(|s| canonical_uuid(s))
        || r.tag.len() > 63
        || !r
            .tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(INVALID);
    }
    let mut db = Session::begin(&r.container, &r.database)?;
    db.run(access_dao::claims(&r.actor, &r.tag))?;
    if db.one(access_dao::profile(&r.actor))? != r.actor {
        return Err(DENIED);
    }
    permitted(&mut db)?;
    let label = r.label.trim_matches(' ');
    if !(1..=200).contains(&label.chars().count()) {
        return Err(INVALID);
    }
    db.run(access_dao::actor_lock(&r.actor))?;
    let current = db
        .one(access_dao::enquiry(&r.enquiry))?
        .parse::<i32>()
        .map_err(|_| DENIED)?;
    permitted(&mut db)?;
    let signature =
        json!({"enquiry":r.enquiry,"version":r.version,"label":label,"expected":r.expected});
    if let Some(row) = db.run(access_dao::previous(&r.actor, &r.request))?.first() {
        let prior = record(row)?;
        if prior["signature"] != signature {
            return Err(INVALID);
        }
        let id = prior["attachment"]
            .as_str()
            .filter(|v| canonical_uuid(v))
            .ok_or(DENIED)?;
        db.commit()?;
        return Ok(id.to_owned());
    }
    if current != r.expected {
        return Err("40001");
    }
    let next = current.checked_add(1).ok_or("54000")?;
    let id = db.one(document_dao::document_id(&r.version))?;
    if !canonical_uuid(&id) {
        return Err(DENIED);
    }
    let doc = record(&db.one(document_dao::document(&id))?)?;
    let version = record(&db.one(document_dao::version(&r.version))?)?;
    if !clean(&doc, &version, &r, &id)
        || db.one(document_dao::siblings(&id))? != r.version
        || !db.run(document_dao::support(&id))?.is_empty()
        || !db.run(document_dao::attached(&id))?.is_empty()
        || (db.one(document_dao::has_course_registry())? == "t"
            && !db.run(document_dao::course(&id))?.is_empty())
    {
        return Err(DENIED);
    }
    let attachment = db.one(
        Query::select()
            .expr(Func::cust("pg_catalog.gen_random_uuid"))
            .build(PostgresQueryBuilder),
    )?;
    let writes = write_dao::Write {
        actor: &r.actor,
        enquiry: &r.enquiry,
        document: &id,
        version: &r.version,
        request: &r.request,
        label,
        signature: &signature.to_string(),
        attachment: &attachment,
        next,
    };
    for statement in writes.statements() {
        db.run(statement)?;
    }
    if r.hold {
        db.run(
            Query::select()
                .expr_as(
                    sea_query::Expr::val(true).cast_as("boolean"),
                    "registry_hold",
                )
                .build(PostgresQueryBuilder),
        )?;
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    db.commit()?;
    Ok(attachment)
}
fn run() -> Result<String> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(16385)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() > 16384 {
        return Err(INVALID);
    }
    match serde_json::from_slice(&bytes).map_err(|_| INVALID)? {
        Request::Schema => Ok(schema::install()),
        Request::Receipt(receipt) => receipt.check(),
        Request::Attach(r) => attach(r),
    }
}
fn main() {
    match run() {
        Ok(value) => println!("{value}"),
        Err(code) => {
            eprintln!("{code}");
            std::process::exit(1)
        }
    }
}
