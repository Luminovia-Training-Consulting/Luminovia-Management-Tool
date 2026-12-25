use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, uuid},
};
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
fn time(value: Option<String>) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
#[derive(Default)]
pub(super) struct Entry<'a> {
    pub key: &'a str,
    pub session: &'a str,
    pub start: String,
    pub end: String,
    pub pause: i32,
    pub note: String,
}
#[derive(Default)]
pub(super) struct Change<'a> {
    pub key: &'a str,
    pub state: &'a str,
    pub prior: i32,
    pub next: i32,
    pub reviewer: Option<&'a str>,
    pub reason: &'a str,
    pub now: String,
}
fn event(kind: &'static str) -> sea_query::SelectStatement {
    business("teaching_timesheets", kind, Expr::col(("c", "id")))
}
fn entry(p: Entry<'_>, revision: Option<(i32, i32, String)>) -> WithQuery {
    let start = time(Some(p.start));
    let end = time(Some(p.end));
    if let Some((prior, next, at)) = revision {
        let null = || Expr::Constant(Option::<String>::None.into());
        let q = Query::update()
            .table(("private", "staff_clock_rows"))
            .value("starts_at", start)
            .value("ends_at", end)
            .value("break_minutes", p.pause)
            .value("note", p.note)
            .value("state", Expr::Constant("draft".into()))
            .value("version", next)
            .value("updated_at", time(Some(at)))
            .value("reviewed_by", null())
            .value("reviewed_at", null())
            .value("review_note", Expr::Constant("".into()))
            .and_where(Expr::col("id").eq(uuid(p.key)))
            .and_where(Expr::col("version").eq(prior))
            .returning_col("id")
            .take();
        business_write(q, event("updated"), None)
    } else {
        let q = Query::insert()
            .into_table(("private", "staff_clock_rows"))
            .columns([
                "id",
                "session_id",
                "lecturer_id",
                "starts_at",
                "ends_at",
                "break_minutes",
                "note",
            ])
            .values_panic([
                uuid(p.key),
                uuid(p.session),
                crate::invoice_repository::builder::auth_uid(),
                start,
                end,
                p.pause.into(),
                p.note.into(),
            ])
            .returning_col("id")
            .take();
        business_write(q, event("created"), None)
    }
}
fn change(p: Change<'_>) -> WithQuery {
    let q = Query::update()
        .table(("private", "staff_clock_rows"))
        .value("state", p.state.to_owned())
        .value("version", p.next)
        .value(
            "reviewed_by",
            Expr::val(p.reviewer.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
        )
        .value("reviewed_at", time(p.reviewer.map(|_| p.now.clone())))
        .value("review_note", p.reason.to_owned())
        .value("updated_at", time(Some(p.now)))
        .and_where(Expr::col("id").eq(uuid(p.key)))
        .and_where(Expr::col("version").eq(p.prior))
        .returning_col("id")
        .take();
    business_write(q, event("updated"), None)
}
pub(super) async fn save(
    db: &mut PgConnection,
    p: Entry<'_>,
    revision: Option<(i32, i32, String)>,
) -> sqlx::Result<u64> {
    let (s, a) = statement(&entry(p, revision));
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
pub(super) async fn review(db: &mut PgConnection, p: Change<'_>) -> sqlx::Result<u64> {
    let (s, a) = statement(&change(p));
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn clock_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            entry(Entry::default(), None),
            entry(Entry::default(), Some((0, 1, String::new()))),
            change(Change::default()),
        ]
        .map(wire)
    });
    static LIST: LazyLock<[&str; 3]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2]]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("private.teaching_timesheets", "id", "all", &*LIST)]);
    &*HOOKS
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_shapes_keep_optimistic_version_checks() {
        let create = wire(entry(
            Entry {
                note: "notes".into(),
                ..Entry::default()
            },
            None,
        ));
        let update = wire(entry(
            Entry {
                note: "notes".into(),
                ..Entry::default()
            },
            Some((8, 9, "at".into())),
        ));
        let review = wire(change(Change {
            reviewer: Some("id"),
            state: "approved",
            prior: 8,
            next: 9,
            ..Change::default()
        }));
        assert_eq!(
            clock_hooks()[0].3,
            [create.as_str(), update.as_str(), review.as_str()]
        );
        for q in [update, review] {
            assert!(q.contains("WHERE") && q.contains("AND \"version\" ="));
            assert!(!q.contains("notes"))
        }
    }
}
