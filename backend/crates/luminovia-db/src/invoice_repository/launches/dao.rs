use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, OnConflict, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};
fn timestamp(raw: String) -> Expr {
    Expr::val(raw).cast_as("text").cast_as("timestamptz")
}
pub(super) async fn subject(db: &mut PgConnection, registration: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "launch_consume_subject"))
            .columns(["registration_id", "user_id"])
            .values_panic([
                uuid(registration),
                crate::invoice_repository::builder::auth_uid(),
            ])
            .on_conflict(
                OnConflict::columns(["registration_id", "user_id"])
                    .do_nothing()
                    .to_owned(),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn selection(
    db: &mut PgConnection,
    hash: Vec<u8>,
    expires: String,
) -> Result<PgQueryResult, sqlx::Error> {
    let source = Query::select()
        .expr(Expr::val(hash))
        .columns(["registration", "version"])
        .expr(crate::invoice_repository::builder::auth_uid())
        .columns(["session_id", "portal_origin"])
        .expr(timestamp(expires))
        .from(("private", "launch_scope"))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "launch_consume_selection"))
            .columns([
                "data_hash",
                "registration_id",
                "registration_version",
                "actor",
                "session_id",
                "portal_origin",
                "expires_at",
            ])
            .select_from_checked(source),
    );
    sqlx::query_with(sql, args).execute(db).await
}
pub(super) struct Hint {
    pub login: Vec<u8>,
    pub message: Vec<u8>,
    pub proof: Vec<u8>,
    pub expires: String,
    pub link: Option<String>,
    pub portal: Option<String>,
}
pub(super) async fn hint(db: &mut PgConnection, h: Hint) -> Result<PgQueryResult, sqlx::Error> {
    let source = Query::select()
        .expr(Expr::val(h.login))
        .expr(Expr::val(h.message))
        .expr(Expr::val(h.proof))
        .columns(["registration", "version"])
        .expr(crate::invoice_repository::builder::auth_uid())
        .column("session_id")
        .expr(timestamp(h.expires))
        .expr(Expr::val(h.link).cast_as("text").cast_as("uuid"))
        .expr(Expr::val(h.portal))
        .from(("private", "launch_scope"))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "launch_prepare_hint"))
            .columns([
                "hint_hash",
                "message_hash",
                "browser_hash",
                "registration_id",
                "registration_version",
                "actor",
                "session_id",
                "expires_at",
                "resource_link_id",
                "portal_origin",
            ])
            .select_from_checked(source),
    );
    sqlx::query_with(sql, args).execute(db).await
}
pub(super) struct Grant {
    pub token: Vec<u8>,
    pub issuer: String,
    pub jwks: String,
    pub verification_key: String,
    pub roster: bool,
    pub grades: bool,
    pub expires: String,
}
pub(super) async fn grant(db: &mut PgConnection, g: Grant) -> Result<PgQueryResult, sqlx::Error> {
    let source = Query::select()
        .expr(Expr::val(g.token))
        .column("id")
        .expr(crate::invoice_repository::builder::auth_uid())
        .column("session_id")
        .expr(Expr::val(g.issuer))
        .expr(Expr::val(g.jwks))
        .expr(
            Expr::val(g.verification_key)
                .cast_as("text")
                .cast_as("jsonb"),
        )
        .expr(Expr::val(g.roster))
        .expr(Expr::val(g.grades))
        .expr(timestamp(g.expires))
        .from(("private", "launch_scope"))
        .and_where(Expr::col("manager").eq(true))
        .and_where(Expr::col("premium").eq(true))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "launch_begin_grant"))
            .columns([
                "token_hash",
                "run_id",
                "actor",
                "session_id",
                "provider_origin",
                "jwks_uri",
                "verification_key",
                "allow_roster",
                "allow_grades",
                "expires_at",
            ])
            .select_from_checked(source),
    );
    sqlx::query_with(sql, args).execute(db).await
}
