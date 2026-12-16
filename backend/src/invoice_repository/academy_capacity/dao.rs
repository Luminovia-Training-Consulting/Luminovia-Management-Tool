use super::{PgConnection, Writer};
use crate::invoice_repository::{
    ReadError,
    builder::{statement, text},
};
use sea_query::Query;

pub(super) struct Facts {
    pub(super) run: String,
    pub(super) learner: String,
    pub(super) edition: String,
    pub(super) published: bool,
    pub(super) draft: bool,
    pub(super) capacity: Option<i32>,
}

impl Writer {
    pub(super) async fn facts(self, db: &mut PgConnection) -> Result<Option<Facts>, ReadError> {
        let view = match self {
            Self::Command => "command_course_capacity",
            Self::Integration => "ciw_course_capacity",
        };
        let (sql, args) = statement(
            Query::select()
                .expr_as(text("run_id"), "run_id")
                .expr_as(text("learner_id"), "learner_id")
                .columns(["edition", "published", "draft", "learner_capacity"])
                .from(("private", view)),
        );
        let row = sqlx::query_as_with(sql, args).fetch_optional(db).await?;
        Ok(row.map(
            |(run, learner, edition, published, draft, capacity)| Facts {
                run,
                learner,
                edition,
                published,
                draft,
                capacity,
            },
        ))
    }

    pub(super) async fn reached(
        self,
        db: &mut PgConnection,
        limit: i32,
    ) -> Result<bool, ReadError> {
        if limit <= 0 {
            return Ok(true);
        }
        let view = match self {
            Self::Command => "command_course_others",
            Self::Integration => "ciw_course_others",
        };
        let (sql, args) = statement(
            Query::select()
                .column("occupied")
                .from(("private", view))
                .limit(1)
                .offset((limit - 1) as u64),
        );
        Ok(sqlx::query_with(sql, args)
            .fetch_optional(db)
            .await?
            .is_some())
    }
}

pub(super) async fn checked(db: &mut PgConnection, key: &str) -> Result<(), sqlx::Error> {
    local_context!(db, "capacity_checked" => key).await?;
    Ok(())
}
