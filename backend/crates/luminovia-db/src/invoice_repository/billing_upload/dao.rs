use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, OnConflict, Order, Query};
use sqlx::{Error, PgConnection};

pub(super) async fn lecturer(db: &mut PgConnection) -> Result<bool, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "case_actor"))
            .and_where(Expr::col("lecturer"))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn receipt(
    db: &mut PgConnection,
    version: &str,
    sha: &str,
) -> Result<Option<String>, Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "billing_upload_write_receipt"))
            .columns(["version_id", "owner_id", "expected_sha256"])
            .values_panic([
                uuid(version),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(sha.to_owned()),
            ])
            .on_conflict(OnConflict::column("version_id").do_nothing().to_owned())
            .returning_col("expected_sha256"),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn lock_profiles(db: &mut PgConnection) -> Result<usize, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "billing_worker_profile"))
            .order_by("id", Order::Asc)
            .lock(LockType::Share),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?.len())
}

pub(super) async fn lock_document(
    db: &mut PgConnection,
    document: &str,
    owner: &str,
) -> Result<Option<String>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("status"))
            .from(("private", "billing_worker_document"))
            .and_where(Expr::col("id").eq(uuid(document)))
            .and_where(Expr::col("owner_id").eq(uuid(owner)))
            .lock(LockType::Update),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
