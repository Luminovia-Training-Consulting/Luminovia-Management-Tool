use super::{PgConnection, Result, Terms};
use futures_core::stream::BoxStream;
use luminovia_backend::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query};
use sqlx::postgres::PgRow;
type Rows<'a, T> = BoxStream<'a, std::result::Result<T, sqlx::Error>>;

pub(super) async fn licence(db: &mut PgConnection, t: &Terms) -> Result<Option<PgRow>> {
    let mut q = Query::select();
    for field in ["starts_at", "expires_at", "grace_until", "terms"] {
        q.expr_as(Expr::col(("l", field)).cast_as("text"), field);
    }
    let (sql, args) = statement(
        q.expr_as(Expr::col(("a", "release_commit")), "access_release")
            .from_as(("private", "installation_identity"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", "installation_verified_licence"),
                "l",
                Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "academy_course_access"),
                "a",
                Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
            )
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("i", "installation_id")).eq(uuid(&t.installation_id)))
            .and_where(Expr::col(("i", "edition")).eq(t.edition.clone())),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn ledger_present(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select().expr(
            Expr::from(
                Func::cust("pg_catalog.to_regclass").arg("supabase_migrations.schema_migrations"),
            )
            .is_not_null(),
        ),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) fn versions(db: &mut PgConnection) -> Rows<'_, PgRow> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("supabase_migrations", "schema_migrations"))
            .order_by("version", Order::Asc),
    );
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) fn sizes(db: &mut PgConnection) -> Rows<'_, i64> {
    let (sql, args) = statement(
        Query::select()
            .column("size_bytes")
            .from(("public", "document_versions")),
    );
    sqlx::query_scalar_with(sql, args).fetch(db)
}

// PostgreSQL evaluates set-returning select items in lockstep. Pair each
// statement with its true subscript and stop at 1, including NULL elements.
// A single subscript on a multidimensional array produces NULL.
pub(super) fn source_at_one() -> Expr {
    let statements = || Expr::col(("ledger", "statements"));
    let pairs = Query::select()
        .expr_as(Func::cust("pg_catalog.unnest").arg(statements()), "item")
        .expr_as(
            Func::cust("pg_catalog.generate_subscripts")
                .arg(statements())
                .arg(1),
            "idx",
        )
        .take();
    let source = Query::select()
        .column("item")
        .from_subquery(pairs, "entries")
        .and_where(Expr::col("idx").eq(1))
        .and_where(Expr::from(Func::cust("pg_catalog.array_ndims").arg(statements())).eq(1))
        .limit(1)
        .take();
    Expr::SubQuery(None, Box::new(source.into()))
}

pub(super) fn inventory(db: &mut PgConnection) -> Rows<'_, PgRow> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .expr_as(source_at_one(), "source")
            .from_as(("supabase_migrations", "schema_migrations"), "ledger")
            .order_by("version", Order::Asc),
    );
    sqlx::query_with(sql, args).fetch(db)
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL fixture socket"]
async fn ledger_uses_exact_subscript_without_transmitting_the_full_array() -> Result<()> {
    use sqlx::{Connection, postgres::PgConnectOptions};
    let socket = std::env::var("LUMINOVIA_DAO_FIXTURE_SOCKET")?;
    let mut db = PgConnection::connect_with(
        &PgConnectOptions::new()
            .socket(socket)
            .database("postgres")
            .options([("default_transaction_read_only", "on")]),
    )
    .await?;
    for (input, expected) in [
        (None, None),
        (Some("{}"), None),
        (Some("{first,second}"), Some("first")),
        (Some("{NULL,next}"), None),
        (Some("[0:1]={zero,one}"), Some("one")),
        (Some("[-1:1]={negative,NULL,one}"), Some("one")),
        (Some("[2:3]={two,three}"), None),
        (Some("{{a,b},{c,d}}"), None),
    ] {
        let ledger = Query::select()
            .expr_as(Expr::val(input).cast_as("text[]"), "statements")
            .take();
        let (sql, args) = statement(
            Query::select()
                .expr(source_at_one())
                .from_subquery(ledger, "ledger"),
        );
        let actual: Option<String> = sqlx::query_scalar_with(sql, args)
            .fetch_one(&mut db)
            .await?;
        assert_eq!(actual.as_deref(), expected, "{input:?}");
    }
    Ok(())
}
