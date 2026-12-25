//! Per-endpoint lock, registration and renewal in the caller's consent transaction.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::{PgConnection, postgres::PgRow};
pub(super) struct Device<'a> {
    pub endpoint: &'a str,
    pub key: &'a str,
    pub secret: &'a str,
    pub token: &'a str,
    pub label: &'a str,
    pub until: String,
}
fn instant(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
impl Device<'_> {
    pub async fn current(&self, db: &mut PgConnection) -> sqlx::Result<Option<PgRow>> {
        let same = Expr::col("p256dh")
            .eq(self.key.to_owned())
            .and(Expr::col("auth_secret").eq(self.secret.to_owned()));
        let (sql, args) = statement(
            Query::select()
                .expr_as(text("id"), "id")
                .expr_as(text("expires_at"), "expires_at")
                .expr_as(text("device_token"), "device_token")
                .columns(["active", "consent_generation"])
                .expr_as(same, "same_keys")
                .from(("private", "channel_write_devices"))
                .and_where(Expr::col("endpoint").eq(self.endpoint.to_owned()))
                .lock(LockType::Update),
        );
        sqlx::query_with(sql, args).fetch_optional(db).await
    }
    pub async fn update(
        self,
        db: &mut PgConnection,
        id: &str,
        generation: i64,
        at: String,
    ) -> sqlx::Result<String> {
        let (sql, args) = statement(
            Query::update()
                .table(("private", "channel_write_devices"))
                .value("p256dh", self.key.to_owned())
                .value("auth_secret", self.secret.to_owned())
                .value("device_token", uuid(self.token))
                .value("label", self.label.to_owned())
                .value("active", true)
                .value("expires_at", instant(self.until))
                .value("updated_at", instant(at))
                .value("consent_generation", generation)
                .and_where(Expr::col("id").eq(uuid(id)))
                .returning(Query::returning().expr(text("id"))),
        );
        sqlx::query_scalar_with(sql, args).fetch_one(db).await
    }
    pub async fn insert(self, db: &mut PgConnection) -> sqlx::Result<String> {
        let (sql, args) = statement(
            Query::insert()
                .into_table(("private", "channel_write_devices"))
                .columns([
                    "user_id",
                    "endpoint",
                    "p256dh",
                    "auth_secret",
                    "device_token",
                    "label",
                    "expires_at",
                ])
                .values_panic([
                    crate::invoice_repository::builder::auth_uid(),
                    Expr::val(self.endpoint.to_owned()),
                    Expr::val(self.key.to_owned()),
                    Expr::val(self.secret.to_owned()),
                    uuid(self.token),
                    Expr::val(self.label.to_owned()),
                    instant(self.until),
                ])
                .returning(Query::returning().expr(text("id"))),
        );
        sqlx::query_scalar_with(sql, args).fetch_one(db).await
    }
}
