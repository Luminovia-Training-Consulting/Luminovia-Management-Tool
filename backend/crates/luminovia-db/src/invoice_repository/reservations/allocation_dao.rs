//! One validated input drives both document and version writes. The reader
//! pins the exact same bound statements during rolling deployment.
use super::allocation::Input;
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, uuid},
};
use sea_query::{
    Expr, ExprTrait, Func, InsertStatement, JoinType, Query, SelectStatement, WithQuery,
};
use sqlx::{Error, PgConnection};
use std::sync::LazyLock;

fn material(action: &'static str) -> SelectStatement {
    let mut q = business("documents", action, Expr::col(("c", "id")));
    q.and_where(Expr::col(("c", "kind")).eq(Expr::Constant("material".into())))
        .and_where(Expr::col(("c", "scope")).is_in([
            Expr::Constant("job_before".into()),
            Expr::Constant("job_after".into()),
        ]));
    q
}
fn create(doc: &str, owner: &str, input: &Input<'_>) -> WithQuery {
    let id = |v: Option<&str>| {
        Expr::val(v.map(str::to_owned))
            .cast_as("text")
            .cast_as("uuid")
    };
    let write = Query::insert()
        .into_table(("private", "reservation_write_document"))
        .columns([
            "id",
            "owner_id",
            "uploaded_by",
            "scope",
            "kind",
            "room_id",
            "job_id",
            "original_name",
            "mime_type",
            "size_bytes",
            "client_id",
            "message_only",
        ])
        .values_panic([
            uuid(doc),
            uuid(owner),
            crate::invoice_repository::builder::auth_uid(),
            Expr::val(input.scope),
            Expr::val(input.kind),
            id(input.room),
            id(input.job),
            Expr::val(input.name),
            Expr::val(input.mime),
            Expr::val(input.size),
            uuid(input.request),
            Expr::val(input.message_only),
        ])
        .returning(Query::returning().columns(["id", "kind", "scope"]))
        .take();
    business_write(
        write,
        material("created"),
        Some(Query::select().column("id").take()),
    )
}
enum Revision<'a> {
    Metadata(&'a Input<'a>),
    Current(&'a str),
}
fn update(edit: Revision<'_>) -> WithQuery {
    let mut write = Query::update();
    write.table(("private", "reservation_write_document"));
    match edit {
        Revision::Metadata(p) => {
            write
                .value("status", Expr::Constant("quarantined".into()))
                .value("original_name", p.name)
                .value("mime_type", p.mime)
                .value("size_bytes", p.size);
        }
        Revision::Current(id) => {
            write.value("current_version_id", uuid(id));
        }
    }
    // Compare the entire restricted document projection in one snapshot. This
    // view contains neither updated_at nor last_seen_at. A no-op emits no event.
    let mut events = material("updated");
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", "reservation_write_document"),
            "previous",
            Expr::col(("previous", "id")).equals(("c", "id")),
        )
        .and_where(
            Expr::col(("previous", "id"))
                .is_null()
                .or(Expr::from(Func::cust("to_jsonb").arg(Expr::col("c")))
                    .ne(Func::cust("to_jsonb").arg(Expr::col("previous")))),
        );
    business_write(
        write.returning_all().take(),
        events,
        Some(Query::select().column("id").take()),
    )
}

fn version(doc: &str, id: &str, n: i32, path: &str, p: &Input<'_>) -> InsertStatement {
    Query::insert()
        .into_table(("private", "reservation_write_version"))
        .columns([
            "id",
            "document_id",
            "version",
            "object_path",
            "original_name",
            "mime_type",
            "size_bytes",
            "uploaded_by",
            "client_id",
        ])
        .values_panic([
            uuid(id),
            uuid(doc),
            Expr::val(n),
            Expr::val(path),
            Expr::val(p.name),
            Expr::val(p.mime),
            Expr::val(p.size),
            crate::invoice_repository::builder::auth_uid(),
            uuid(p.request),
        ])
        .take()
}
pub(super) async fn save(
    db: &mut PgConnection,
    doc: &str,
    owner: &str,
    p: &Input<'_>,
) -> Result<(), Error> {
    let q = if p.replace.is_some() {
        update(Revision::Metadata(p))
    } else {
        create(doc, owner, p)
    };
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn record(
    db: &mut PgConnection,
    doc: &str,
    id: &str,
    n: i32,
    path: &str,
    p: &Input<'_>,
) -> Result<(), Error> {
    let (sql, args) = statement(&version(doc, id, n, path, p));
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    let (sql, args) = statement(&update(Revision::Current(id)));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub fn reservation_signatures() -> &'static [String; 4] {
    static SQL: LazyLock<[String; 4]> = LazyLock::new(|| {
        let p = Input::personal("", "", 0, "", "");
        [
            wire(create("", "", &p)),
            wire(update(Revision::Metadata(&p))),
            wire(update(Revision::Current(""))),
            statement(&version("", "", 0, "", &p)).0.0,
        ]
    });
    &SQL
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn reservation_hooks() -> &'static [Hook] {
    static DOCS: LazyLock<[&str; 3]> = LazyLock::new(|| {
        let [create, edit, current, _] = reservation_signatures();
        [create, edit, current]
    });
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("public.documents", "id", "job_material", &*DOCS)]);
    &*HOOKS
}
