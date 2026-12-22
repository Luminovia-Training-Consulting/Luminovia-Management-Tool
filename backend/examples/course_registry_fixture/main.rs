//! Disposable optional-registry harness. Never linked into the application.
mod access_dao;
mod document_dao;
mod receipt_dao;
mod schema {
    //! Minimal private registries for the course document isolation fixture.
    use sea_query::{ColumnDef, ForeignKey, Func, Index, PostgresQueryBuilder, Table};

    fn document_registry(table: &'static str) -> String {
        Table::create()
            .table(("private", table))
            .col(ColumnDef::new("document_id").uuid().primary_key())
            .foreign_key(
                ForeignKey::create()
                    .from_col("document_id")
                    .to(("public", "documents"), "id"),
            )
            .to_string(PostgresQueryBuilder)
    }

    fn schema() -> Vec<String> {
        vec![
            document_registry("support_attachments"),
            document_registry("accounting_customer_invoices"),
            Table::create()
                .table(("private", "website_enquiries"))
                .col(ColumnDef::new("id").uuid().primary_key())
                .col(ColumnDef::new("version").integer().not_null().default(1))
                .col(
                    ColumnDef::new("updated_at")
                        .timestamp_with_time_zone()
                        .default(Func::cust("clock_timestamp")),
                )
                .to_string(PostgresQueryBuilder),
            Table::create()
                .table(("private", "website_enquiry_events"))
                .col(ColumnDef::new("enquiry_id").uuid())
                .col(ColumnDef::new("actor_id").uuid())
                .col(ColumnDef::new("action").text())
                .col(ColumnDef::new("reason").text())
                .to_string(PostgresQueryBuilder),
            Table::create()
                .table(("private", "website_enquiry_attachments"))
                .col(
                    ColumnDef::new("id")
                        .uuid()
                        .primary_key()
                        .default(Func::cust("gen_random_uuid")),
                )
                .col(ColumnDef::new("enquiry_id").uuid().not_null())
                .col(ColumnDef::new("document_id").uuid().not_null().unique_key())
                .col(ColumnDef::new("version_id").uuid().not_null().unique_key())
                .col(ColumnDef::new("label").text())
                .col(ColumnDef::new("attached_by").uuid())
                .col(
                    ColumnDef::new("attached_at")
                        .timestamp_with_time_zone()
                        .default(Func::cust("clock_timestamp")),
                )
                .foreign_key(
                    ForeignKey::create()
                        .from_col("enquiry_id")
                        .to(("private", "website_enquiries"), "id"),
                )
                .foreign_key(
                    ForeignKey::create()
                        .from_col("document_id")
                        .to(("public", "documents"), "id"),
                )
                .foreign_key(
                    ForeignKey::create()
                        .from_col("version_id")
                        .to(("public", "document_versions"), "id"),
                )
                .to_string(PostgresQueryBuilder),
            Table::create()
                .table(("private", "website_enquiry_attachment_requests"))
                .col(ColumnDef::new("actor_id").uuid())
                .col(ColumnDef::new("request_id").uuid())
                .col(ColumnDef::new("signature").json_binary())
                .col(ColumnDef::new("attachment_id").uuid())
                .primary_key(Index::create().col("actor_id").col("request_id"))
                .to_string(PostgresQueryBuilder),
        ]
    }

    // SeaQuery has no privilege DDL. Keep the fixture ACL fixed, with no external inputs.
    pub(super) fn install() -> String {
        let mut statements = schema();
        statements.push(
            concat!(
                "REVOKE ALL ON private.support_attachments,private.accounting_customer_invoices,",
                "private.website_enquiries,private.website_enquiry_events,",
                "private.website_enquiry_attachments,private.website_enquiry_attachment_requests ",
                "FROM PUBLIC,anon,authenticated,service_role"
            )
            .to_owned(),
        );
        format!("{};", statements.join(";\n"))
    }
}
mod session {
    //! Test-only transport to the same disposable database as the historical course RPCs.
    //! psql 16+ sends the statement and parameters separately over the extended protocol.
    use super::{Result, Statement};
    use sea_query::Value;
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    };

    pub(super) struct Session {
        child: Child,
        input: ChildStdin,
        rows: BufReader<ChildStdout>,
    }

    const FAILED: &str = "XX000";

    fn parameter(v: Value) -> Result<String> {
        let value = match v {
            Value::String(Some(s)) => s,
            Value::Int(Some(n)) => n.to_string(),
            Value::BigInt(Some(n)) => n.to_string(),
            Value::BigUnsigned(Some(n)) => n.to_string(),
            Value::Bool(Some(v)) => v.to_string(),
            _ => return Err(FAILED),
        };
        if value.contains('\0') {
            return Err("22023");
        }
        // Encode every byte so neither line breaks nor psql metacharacters
        // can terminate the bind argument or introduce a client command.
        Ok(value.bytes().map(|b| format!("\\{b:03o}")).collect())
    }

    impl Session {
        pub(super) fn begin(container: &str, database: &str) -> Result<Self> {
            let suffix = container
                .strip_prefix("supabase_db_luminovia-portal")
                .ok_or(FAILED)?;
            if !(suffix.is_empty()
                || suffix == "-test"
                || suffix.starts_with("-test-")
                    && suffix
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-'))
                || !database.strip_prefix("course_privacy_").is_some_and(|s| {
                    s.len() == 32
                        && s.bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                })
            {
                return Err(FAILED);
            }
            let mut child = Command::new("docker")
                .args([
                    "exec",
                    "-i",
                    container,
                    "psql",
                    "-U",
                    "postgres",
                    "-d",
                    database,
                    "-X",
                    "-qAt",
                    "-v",
                    "ON_ERROR_STOP=1",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|_| FAILED)?;
            let mut input = child.stdin.take().ok_or(FAILED)?;
            let rows = BufReader::new(child.stdout.take().ok_or(FAILED)?);
            luminovia_backend::transaction_dao::ScriptProfile::Provision
                .begin(&mut input)
                .map_err(|_| FAILED)?;
            Ok(Self { child, input, rows })
        }
        pub(super) fn run(&mut self, (statement, values): Statement) -> Result<Vec<String>> {
            let mut command = statement;
            if !values.0.is_empty() {
                command.push_str("\n\\bind");
                for v in values.0 {
                    command.push_str(&format!(" '{}'", parameter(v)?));
                }
            }
            self.exchange(&command)
        }
        fn exchange(&mut self, query: &str) -> Result<Vec<String>> {
            writeln!(self.input, "{query}\n\\g\n\\echo registry_done").map_err(|_| FAILED)?;
            self.input.flush().map_err(|_| FAILED)?;
            let mut rows = Vec::new();
            loop {
                let mut line = String::new();
                if self.rows.read_line(&mut line).map_err(|_| FAILED)? == 0 {
                    return Err(FAILED);
                }
                let line = line.trim_end();
                if line == "registry_done" {
                    return Ok(rows);
                }
                if rows.len() >= 2 || line.len() > 65536 {
                    return Err(FAILED);
                }
                rows.push(line.to_owned());
            }
        }
        pub(super) fn one(&mut self, q: Statement) -> Result<String> {
            let mut rows = self.run(q)?;
            if rows.len() != 1 {
                return Err("42501");
            }
            Ok(rows.remove(0))
        }
        pub(super) fn commit(mut self) -> Result<()> {
            self.exchange("COMMIT")?;
            Ok(())
        }
    }
    impl Drop for Session {
        fn drop(&mut self) {
            // Closing the session rolls back every uncommitted rejection.
            let _ = writeln!(self.input, "\\q");
            let _ = self.child.wait();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn bind_arguments_never_interpret_client_commands() {
            assert_eq!(
                parameter("'\n\\q".to_string().into()).unwrap(),
                "\\047\\012\\134\\161"
            );
            assert!(parameter("bad\0".to_string().into()).is_err());
        }
    }
}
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
