//! Bound statements for course-series planning. The caller retains its transaction.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::PgConnection;

fn template_query(template: &str, org: &str, manager: bool) -> SelectStatement {
    Query::select()
        .column("exam_required")
        .from(("private", "calendar_templates"))
        .and_where(Expr::col("id").eq(uuid(template)))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(
            Expr::col("owner_organisation_id")
                .eq(uuid(org))
                .or(Expr::val(manager).and(Expr::col("owner_organisation_id").is_null())),
        )
        .and_where(
            Expr::val(manager).or(Expr::col("building_block_id")
                .is_null()
                .and(Expr::col("building_block_source_id").is_null())),
        )
        .lock_shared()
        .to_owned()
}

/// Lock the visible template while the series is created.
pub(super) async fn exam_required(
    db: &mut PgConnection,
    template: &str,
    org: &str,
    manager: bool,
) -> Result<Option<bool>, sqlx::Error> {
    let (sql, args) = statement(&template_query(template, org, manager));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

/// Record the request after all runs have been created in the same transaction.
pub(super) async fn record_request(
    db: &mut PgConnection,
    request: Option<String>,
    digest: Vec<u8>,
    runs: String,
    org: String,
    zone: String,
    patterns: String,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "calendar_requests"))
            .columns([
                "actor_id",
                "request_id",
                "request_digest",
                "run_ids",
                "organisation_id",
                "time_zone",
                "patterns",
            ])
            .values_panic([
                Func::cust("auth.uid").into(),
                Expr::val(request).cast_as("text").cast_as("uuid"),
                Expr::val(digest),
                Expr::val(runs).cast_as("text").cast_as("uuid[]"),
                Expr::val(org).cast_as("text").cast_as("uuid"),
                Expr::val(zone),
                Expr::val(patterns).cast_as("text").cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_read_keeps_scope_and_shared_lock() {
        let (sql, _) = statement(&template_query("template-input", "org-input", true));
        let sql = sql.0.as_str();
        assert!(!sql.contains("template-input") && !sql.contains("org-input"));
        assert!(sql.contains("IS NULL"));
        assert!(sql.ends_with("FOR SHARE"));
        assert!(!sql.contains(" OF "));
    }
}

// A series contains at most twelve runs. Keep receipt and visibility in one snapshot.
// A left join preserves the distinction between an unknown request and one whose
// original runs are no longer available to the caller.
pub(super) async fn previous(
    db: &mut PgConnection,
    request: &str,
    org: &str,
) -> Result<Option<(Vec<u8>, Vec<String>, Vec<String>)>, sqlx::Error> {
    use sea_query::{JoinType, extension::postgres::PgFunc};
    let (sql, args) = statement(
        Query::select()
            .column(("q", "request_digest"))
            .expr(Expr::col(("q", "run_ids")).cast_as("text[]"))
            .expr(Expr::col(("r", "id")).cast_as("text"))
            .from_as(("private", "calendar_requests"), "q")
            .join_as(
                JoinType::LeftJoin,
                ("private", "calendar_runs"),
                "r",
                Expr::col(("r", "id"))
                    .eq(PgFunc::any(Expr::col(("q", "run_ids"))))
                    .and(Expr::col(("r", "organisation_id")).eq(uuid(org))),
            )
            .and_where(Expr::col(("q", "request_id")).eq(uuid(request)))
            .and_where(Expr::col(("q", "actor_id")).eq(Func::cust("auth.uid"))),
    );
    type Row = (Vec<u8>, Vec<String>, Option<String>);
    let mut rows = sqlx::query_as_with::<_, Row, _>(sql, args)
        .fetch_all(db)
        .await?
        .into_iter();
    let Some((digest, ids, first)) = rows.next() else {
        return Ok(None);
    };
    let available = first
        .into_iter()
        .chain(rows.filter_map(|(_, _, id)| id))
        .collect();
    Ok(Some((digest, ids, available)))
}
use crate::invoice_repository::activity_dao::{business, business_write, wire};
use sea_query::WithQuery;
use std::sync::LazyLock;
fn exam(run: &str) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "calendar_exam"))
        .columns(["run_id", "required", "updated_by"])
        .values_panic([
            uuid(run),
            Expr::Constant(true.into()),
            Func::cust("auth.uid").into(),
        ])
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    business_write(
        write,
        business("course_exam_settings", "created", uuid(run)),
        None,
    )
}
fn assignment(run: &str, org: &str, class: &str) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "calendar_assignment"))
        .columns(["course_id", "organisation_id", "class_id", "version"])
        .values_panic([uuid(run), uuid(org), uuid(class), Expr::Constant(1.into())])
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    business_write(
        write,
        business("course_class_assignments", "created", uuid(run)),
        None,
    )
}
pub(super) async fn require_exam(db: &mut PgConnection, run: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&exam(run));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn assign(
    db: &mut PgConnection,
    run: &str,
    org: &str,
    class: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&assignment(run, org, class));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(in crate::invoice_repository::course_series) fn setup_signatures() -> &'static [&'static str; 2]
{
    static SQL: LazyLock<[String; 2]> =
        LazyLock::new(|| [wire(exam("")), wire(assignment("", "", ""))]);
    static COMMANDS: LazyLock<[&str; 2]> = LazyLock::new(|| [&SQL[0], &SQL[1]]);
    &COMMANDS
}
