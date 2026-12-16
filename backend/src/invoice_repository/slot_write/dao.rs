use super::Target;
use crate::invoice_repository::builder::{statement, text, uuid};
use futures_core::stream::BoxStream;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, InsertStatement, JoinType, LockType, Order,
    Query, SelectStatement, WithQuery,
};
use sqlx::{
    Error, PgConnection,
    postgres::{PgQueryResult, PgRow},
};

fn profile() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("private", "slot_writer_profile"))
        .lock(LockType::Share)
        .take()
}
fn busy(first: String, last: String) -> SelectStatement {
    let at = |value: String| Expr::val(value).cast_as("text").cast_as("timestamptz");
    Query::select()
        .expr(text("starts_at"))
        .expr(text("ends_at"))
        .from(("private", "slot_writer_busy"))
        .and_where(Expr::col("ends_at").gt(at(first)))
        .and_where(Expr::col("starts_at").lt(at(last)))
        .limit(50001)
        .take()
}
fn insert(
    target: Target,
    claim: &str,
    teacher: &str,
    starts: Vec<String>,
    ends: Vec<String>,
) -> InsertStatement {
    let times = |values: Vec<String>| {
        Func::cust("unnest").arg(Expr::val(values).cast_as("text[]").cast_as("timestamptz[]"))
    };
    let slots = Query::select()
        .expr(uuid(claim))
        .expr(uuid(teacher))
        .expr(times(starts))
        .expr(times(ends))
        .take();
    Query::insert()
        .into_table(("private", target.views().1))
        .columns(["claim_id", "lecturer_id", "starts_at", "ends_at"])
        .select_from(slots)
        .expect("fixed assignment fields")
        .take()
}
pub(super) async fn lock(db: &mut PgConnection) -> Result<bool, Error> {
    let (sql, args) = statement(&profile());
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn windows(
    db: &mut PgConnection,
    first: String,
    last: String,
) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(&busy(first, last));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn reserve(
    db: &mut PgConnection,
    target: Target,
    claim: &str,
    teacher: &str,
    starts: Vec<String>,
    ends: Vec<String>,
) -> Result<PgQueryResult, Error> {
    let (sql, args) = statement(&insert(target, claim, teacher, starts, ends));
    sqlx::query_with(sql, args)
        .persistent(false)
        .execute(db)
        .await
}

// Only the order of personal boundaries may leave the scoped view. At equal
// instants, process closures first so consecutive appointments can touch.
fn academy() -> WithQuery {
    let exists = |view: &'static str| {
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", view))
            .take()
    };
    let mut staff = CommonTableExpression::new();
    staff.table_name("staff").materialized(true).query(
        Query::select()
            .columns([("p", "teacher"), ("p", "blocked"), ("t", "time_zone")])
            .expr_as(
                Expr::exists(
                    exists("academy_staff_link")
                        .and_where(Expr::col("released_at").is_null())
                        .take(),
                ),
                "assigned",
            )
            .expr_as(
                Expr::exists(exists("academy_assignment_other_request")),
                "prior_claim",
            )
            .from_as(("private", "academy_staff_target"), "t")
            .from_as(("private", "academy_staff_profile"), "p")
            .take(),
    );
    let lesson = Expr::case(
        Expr::col(("b", "course_slot")).and(Expr::col(("b", "opening"))),
        Expr::col(("b", "boundary_at")).cast_as("text"),
    )
    .finally(Expr::Constant(Option::<String>::None.into()));
    let mut q = WithQuery::new();
    q.cte(staff).query(
        Query::select()
            .columns([
                ("s", "teacher"),
                ("s", "blocked"),
                ("s", "time_zone"),
                ("s", "assigned"),
                ("s", "prior_claim"),
                ("b", "course_slot"),
                ("b", "opening"),
            ])
            .expr_as(lesson, "lesson_start")
            .from_as("staff", "s")
            .join_as(
                JoinType::LeftJoin,
                ("private", "academy_staff_boundaries"),
                "b",
                Expr::col(("s", "teacher"))
                    .and(Expr::col(("s", "blocked")).not())
                    .and(Expr::col(("s", "assigned")).not()),
            )
            .order_by(("b", "boundary_at"), Order::Asc)
            .order_by(("b", "opening"), Order::Asc)
            .take(),
    );
    q
}
pub(super) fn boundaries(db: &mut PgConnection) -> BoxStream<'_, Result<PgRow, Error>> {
    let (sql, args) = statement(&academy());
    sqlx::query_with(sql, args).fetch(db)
}
pub fn academy_signature() -> String {
    statement(&academy()).0.0
}
pub fn profile_signature() -> String {
    statement(&profile()).0.0
}
pub fn busy_signature() -> String {
    statement(&busy(String::new(), String::new())).0.0
}
pub fn insert_signature(target: Target) -> String {
    statement(&insert(target, "", "", vec![], vec![])).0.0
}

/// Populate the job from sessions of the same scoped course run.
#[derive(Clone, Copy)]
pub enum JobSlots {
    Import,
    Block,
}
impl JobSlots {
    fn command(self, job: &str, run: &str) -> WithQuery {
        use crate::invoice_repository::activity_dao::{business, business_write};
        let (target, source) = match self {
            Self::Import => ("act_import_slots", "import_sessions"),
            Self::Block => ("act_block_load_slots", "block_load_times"),
        };
        let slots = Query::select()
            .expr(uuid(job))
            .columns(["id", "starts_at", "ends_at"])
            .from(("private", source))
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .take();
        let write = Query::insert()
            .into_table(("private", target))
            .columns(["job_id", "course_session_id", "starts_at", "ends_at"])
            .select_from(slots)
            .expect("fixed job session fields")
            .returning_col("id")
            .take();
        business_write(
            write,
            business("job_sessions", "created", Expr::col(("c", "id"))),
            None,
        )
    }
    pub(in crate::invoice_repository) async fn create(
        self,
        db: &mut PgConnection,
        job: &str,
        run: &str,
    ) -> Result<(), Error> {
        let (sql, args) = statement(&self.command(job, run));
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
    pub fn signature(self) -> &'static str {
        static SQL: std::sync::LazyLock<[String; 2]> = std::sync::LazyLock::new(|| {
            [JobSlots::Import, JobSlots::Block].map(|s| statement(&s.command("", "")).0.0)
        });
        &SQL[self as usize]
    }
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn job_slot_hooks() -> &'static [Hook] {
    use std::sync::LazyLock;
    static SQL: LazyLock<[&str; 2]> =
        LazyLock::new(|| [JobSlots::Import.signature(), JobSlots::Block.signature()]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("public.job_sessions", "id", "all", &*SQL)]);
    &*HOOKS
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures_preserve_scope_and_bind_all_values() {
        for target in Target::ALL {
            let (sql, _) = statement(&insert(
                target,
                "private-claim",
                "private-teacher",
                vec!["private-start".into()],
                vec!["private-end".into()],
            ));
            assert_eq!(sql.0, insert_signature(target));
            assert!(sql.0.contains(target.views().1));
            assert!(!sql.0.contains("private-"));
        }
        let sql = academy_signature();
        assert!(sql.contains("CASE WHEN") && sql.contains("lesson_start"));
        assert!(!sql.contains("$1"));
    }
}
