use super::{DENIED, PgConnection, Result};
use crate::invoice_repository::{
    activity_dao::{state_write_for, wire},
    builder::{statement, uuid},
    context_dao::{self, Marker},
};
use sea_query::{CommonTableExpression, Expr, ExprTrait, Func, Query, WithQuery};
use std::sync::LazyLock;
use zeroize::Zeroizing;
pub(super) enum Transport {
    Smtp,
    Imap,
}
impl Transport {
    fn designation(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Smtp => (
                "Luminovia SMTP transport credentials",
                "mail_save_smtp",
                "smtp_secret_id",
                "mail_save_old_smtp",
            ),
            Self::Imap => (
                "Luminovia IMAP transport credentials",
                "mail_save_imap",
                "imap_secret_id",
                "mail_save_old_imap",
            ),
        }
    }
}
pub(super) async fn rotate(
    db: &mut PgConnection,
    kind: Transport,
    credentials: Zeroizing<String>,
) -> Result<()> {
    let (description, settings, column, prior) = kind.designation();
    // Supply the secret straight to SQLx. SeaQuery only handles its parameter
    // shape, so no additional plaintext String survives in the query builder.
    let (s, _) = statement(
        Query::select().expr(
            Expr::from(
                Func::cust("vault.create_secret")
                    .arg(Expr::val("").cast_as("text"))
                    .arg(Expr::Constant(Option::<String>::None.into()).cast_as("text"))
                    .arg(Expr::Constant(description.into()).cast_as("text"))
                    .arg(Expr::Constant(Option::<String>::None.into()).cast_as("uuid")),
            )
            .cast_as("text"),
        ),
    );
    context_dao::apply(db, [Marker::text("role", "none")]).await?;
    let id: String = sqlx::query_scalar_with(s, sqlx::postgres::PgArguments::default())
        .bind(credentials.as_str())
        .fetch_one(&mut *db)
        .await?;
    drop(credentials);
    context_dao::apply(db, [Marker::text("role", "authenticated")]).await?;
    // Both operations use one snapshot. The delete view must see the old
    // reference, and must only retire it when its replacement succeeded.
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(
        Query::update()
            .table(("private", settings))
            .value(column, uuid(&id))
            .returning(Query::returning().column("version"))
            .take(),
    );
    let mut retired = CommonTableExpression::new();
    retired.table_name("retired").query(
        Query::delete()
            .from_table(("private", prior))
            .and_where(Expr::exists(
                Query::select().column("version").from("changed").take(),
            ))
            .to_owned(),
    );
    let mut combined = WithQuery::new();
    combined
        .cte(changed)
        .cte(retired)
        .query(Query::select().column("version").from("changed").take());
    let (s, a) = statement(&combined);
    sqlx::query_with(s, a)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
fn audit_query(version: i32, details: String) -> WithQuery {
    let mut q = Query::insert();
    q.into_table(("private", "mail_save_audit"))
        .columns(["actor_id", "settings_version", "action", "details"])
        .values_panic([
            Func::cust("auth.uid").into(),
            version.into(),
            Expr::Constant("saved".into()),
            Expr::val(details).cast_as("text").cast_as("jsonb"),
        ])
        .returning(Query::returning().expr(Expr::val(1)));
    state_write_for(
        q,
        "mail.saved",
        Expr::Constant(Option::<String>::None.into()).cast_as("uuid"),
        None,
    )
}
pub(super) async fn audit(db: &mut PgConnection, version: i32, details: String) -> Result<()> {
    let (s, a) = statement(&audit_query(version, details));
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub fn mail_state_statements() -> &'static [&'static str] {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(audit_query(0, String::new())));
    static LIST: LazyLock<[&str; 1]> = LazyLock::new(|| [&SQL]);
    &*LIST
}
