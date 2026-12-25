use crate::invoice_repository::{
    activity_dao::wire,
    builder::{statement, uuid},
    period::write_time,
    scoped_activity_dao::enrolment_events,
};
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
const VIEW: &str = "enrol_write_registration";
pub(super) enum Registration<'a> {
    Create(&'a str, &'a str, &'a str, Option<i32>, Option<i32>),
    Update(&'a str, Option<i32>),
    Cancel,
}
impl Registration<'_> {
    fn query(self, now: &str) -> WithQuery {
        let at = Expr::val(now).cast_as("text").cast_as("timestamptz");
        match self {
            Self::Create(run, user, status, content, policy) => {
                let q = Query::insert()
                    .into_table(("private", VIEW))
                    .columns([
                        "course_run_id",
                        "user_id",
                        "status",
                        "enrolled_by",
                        "course_content_version",
                        "course_completion_policy_version",
                    ])
                    .values_panic([
                        uuid(run),
                        uuid(user),
                        Expr::val(status),
                        crate::invoice_repository::builder::auth_uid(),
                        Expr::val(content),
                        Expr::val(policy),
                    ])
                    .returning(Query::returning().columns(["course_run_id", "user_id"]))
                    .take();
                enrolment_events(q, "created", None, now)
            }
            Self::Update(status, content) => {
                let q = Query::update()
                    .table(("private", VIEW))
                    .value("status", status)
                    .value("course_content_version", content)
                    .value("updated_at", at)
                    .returning_all()
                    .take();
                enrolment_events(q, "updated", Some(VIEW), now)
            }
            Self::Cancel => {
                let q = Query::update()
                    .table(("private", VIEW))
                    .value("status", "removed")
                    .value("updated_at", at)
                    .and_where(Expr::col("status").eq("enrolled"))
                    .returning(Query::returning().columns(["course_run_id", "user_id"]))
                    .take();
                enrolment_events(q, "updated", None, now)
            }
        }
    }
    pub(super) async fn apply(self, db: &mut PgConnection) -> sqlx::Result<u64> {
        let (s, a) = statement(&self.query(&write_time()));
        Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
    }
}
pub fn registration_statements() -> &'static [&'static str; 3] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            Registration::Create("", "", "", None, None),
            Registration::Update("", None),
            Registration::Cancel,
        ]
        .map(|r| wire(r.query("")))
    });
    static LIST: LazyLock<[&str; 3]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2]]);
    &LIST
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_hooks_bind_status_time_and_both_pins() {
        let commands = [
            Registration::Create("run", "person", "completed", Some(1), Some(2)),
            Registration::Update("removed", Some(2)),
            Registration::Cancel,
        ];
        for (i, r) in commands.into_iter().enumerate() {
            let shape = wire(r.query("timestamp"));
            assert_eq!(shape, registration_statements()[i]);
            assert!(shape.contains("command_participant_events"));
            assert_eq!(shape.contains("previous"), i == 1);
        }
    }
}
