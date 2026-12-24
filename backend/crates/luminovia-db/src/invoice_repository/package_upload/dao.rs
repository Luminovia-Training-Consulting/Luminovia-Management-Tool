use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, uuid},
};
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
fn package_query(h5p: bool, version: &str, run: &str, hash: String) -> sea_query::InsertStatement {
    let table = if h5p {
        "upload_new_h5p"
    } else {
        "upload_new_scorm"
    };
    Query::insert()
        .into_table(("private", table))
        .columns(["version_id", "run_id", "expected_sha256"])
        .values_panic([uuid(version), uuid(run), Expr::val(hash)])
        .take()
}
pub(super) async fn package(
    db: &mut PgConnection,
    h5p: bool,
    version: &str,
    run: &str,
    hash: String,
) -> sqlx::Result<()> {
    let (s, a) = statement(&package_query(h5p, version, run, hash));
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
fn submission_query(
    version: &str,
    run: &str,
    hash: String,
    exam: bool,
    assignment: Option<String>,
    revision: Option<i32>,
) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "upload_new_submission"))
        .columns([
            "version_id",
            "run_id",
            "expected_sha256",
            "is_exam",
            "assignment_id",
            "assignment_version",
        ])
        .values_panic([
            uuid(version),
            uuid(run),
            Expr::val(hash),
            Expr::val(exam),
            Expr::val(assignment).cast_as("text").cast_as("uuid"),
            Expr::val(revision),
        ])
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    business_write(
        write,
        business("course_submissions", "created", uuid(run)),
        None,
    )
}
pub(super) async fn submission(
    db: &mut PgConnection,
    version: &str,
    run: &str,
    hash: String,
    exam: bool,
    assignment: Option<String>,
    revision: Option<i32>,
) -> sqlx::Result<()> {
    let (s, a) = statement(&submission_query(
        version, run, hash, exam, assignment, revision,
    ));
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub fn upload_submission_statement() -> &'static str {
    static SQL: LazyLock<String> =
        LazyLock::new(|| wire(submission_query("", "", String::new(), false, None, None)));
    &SQL
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exam_and_assignment_share_bound_submission_shape() {
        assert_eq!(
            wire(submission_query(
                "ver",
                "run",
                "secret".into(),
                true,
                Some("assignment".into()),
                Some(1)
            )),
            upload_submission_statement()
        );
        for h5p in [true, false] {
            let sql = statement(&package_query(h5p, "ver", "run", "secret".into()))
                .0
                .0;
            assert_eq!(sql.contains("upload_new_h5p"), h5p);
            assert!(!sql.contains("secret"));
        }
    }
}
