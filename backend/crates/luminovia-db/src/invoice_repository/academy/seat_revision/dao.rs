use super::{PgConnection, Result};
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query};

#[derive(Clone, Copy)]
pub(super) enum Target {
    Activation,
    Invitation,
    Identity,
    Installation,
}
impl Target {
    fn table(self) -> (&'static str, &'static str) {
        (
            "private",
            match self {
                Self::Activation => "academy_activation_seat",
                Self::Invitation => "invite_academy_seat",
                Self::Identity => "identity_semaphore",
                Self::Installation => "academy_seat_revision",
            },
        )
    }

    pub(super) async fn lock(self, db: &mut PgConnection) -> Result<Option<i64>> {
        let mut query = Query::select();
        query.column("revision").from(self.table());
        if matches!(self, Self::Installation) {
            query.and_where(Expr::col("singleton"));
        }
        let (sql, args) = statement(query.lock_exclusive());
        Ok(sqlx::query_scalar_with(sql, args)
            .fetch_optional(db)
            .await?)
    }

    pub(super) async fn save(
        self,
        db: &mut PgConnection,
        previous: i64,
        next: i64,
    ) -> Result<Option<i64>> {
        let mut query = Query::update();
        query
            .table(self.table())
            .value("revision", next)
            .and_where(Expr::col("revision").eq(previous));
        if matches!(self, Self::Installation) {
            query.and_where(Expr::col("singleton"));
        }
        let (sql, args) = statement(query.returning_col("revision"));
        Ok(sqlx::query_scalar_with(sql, args)
            .fetch_optional(db)
            .await?)
    }
}
