use super::{Cursor, INVALID, Result};
use crate::invoice_repository::builder::{literal_pattern, statement, text, uuid};
use sea_query::{
    Expr, ExprTrait, Func, LikeExpr, Order, Query, SelectStatement, extension::postgres::PgExpr,
};
use sqlx::{PgConnection, postgres::PgRow};
fn lookup(
    kind: &str,
    term: &str,
    after: Option<&Cursor>,
    remaining: i64,
) -> Result<SelectStatement> {
    let mut q = Query::select().expr_as(text("id"), "key_id").take();
    let (table, title) = match kind {
        "clients" => ("search_clients", "name"),
        "contracts" => ("search_contracts", "title"),
        "courses" => ("search_courses", "title"),
        "files" => ("filing_visible", "original_name"),
        "finance" => ("search_finance", "number"),
        "forum" => ("search_threads", "title"),
        "jobs" => ("search_jobs", "title"),
        "people" => ("search_people", "display_name"),
        "wiki" => ("search_wiki", "title"),
        _ => return Err(INVALID),
    };
    let subject = Expr::col(title);
    let order = Expr::from(Func::lower(subject.clone()));
    q.expr_as(subject.clone(), "title")
        .expr_as(order.clone(), "sort_key")
        .from_as(("private", table), "s");
    match kind {
        "clients" => {
            q.columns(["manager", "member"]);
        }
        "courses" => {
            q.expr_as(Expr::col("customer"), "detail").column("premium");
        }
        "jobs" => {
            q.expr_as(Expr::col("customer"), "detail");
        }
        "finance" => {
            q.expr_as(text("currency"), "detail");
        }
        "wiki" => {
            q.expr_as(text("locale"), "detail");
        }
        "files" => {
            q.and_where(Expr::col("status").eq("clean"));
        }
        _ => (),
    }
    let body = match kind {
        "courses" => Expr::from(
            Func::cust("concat_ws")
                .arg(Expr::val(" ").cast_as("text"))
                .arg(subject)
                .arg(Expr::col("description"))
                .arg(Expr::col("customer")),
        ),
        "jobs" => subject
            .concatenate(" ")
            .concatenate(Expr::col("description"))
            .concatenate(" ")
            .concatenate(Expr::col("customer")),
        "people" => subject
            .concatenate(" ")
            .concatenate(Expr::col("bio_de"))
            .concatenate(" ")
            .concatenate(Expr::col("bio_en")),
        "wiki" => subject
            .concatenate(" ")
            .concatenate(Expr::col("content_text")),
        _ => subject,
    };
    let pattern = literal_pattern(term);
    let contains = |body: Expr| {
        Expr::from(Func::lower(body)).like(LikeExpr::new(pattern.clone()).escape('\\'))
    };
    let mut predicate = contains(body);
    if kind == "forum" {
        let posts = Query::select()
            .column("thread_id")
            .from(("private", "search_posts"))
            .and_where(Expr::col("thread_id").equals(("s", "id")))
            .and_where(contains(Expr::col("content_text")))
            .take();
        predicate = predicate.or(Expr::exists(posts));
    }
    q.and_where(predicate);
    if let Some(cursor) = after {
        q.and_where(
            Expr::tuple([order.clone(), Expr::col("id")]).gt(Expr::tuple([
                Expr::val(cursor.title.clone()),
                uuid(&cursor.id),
            ])),
        );
    }
    Ok(q.order_by_expr(order, Order::Asc)
        .order_by("id", Order::Asc)
        .limit(remaining.try_into().map_err(|_| INVALID)?)
        .take())
}
pub(super) async fn rows(
    db: &mut PgConnection,
    kind: &str,
    term: &str,
    after: Option<&Cursor>,
    remaining: i64,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&lookup(kind, term, after, remaining)?);
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
#[test]
fn literal_terms_and_cursor_never_enter_query_text() {
    let cursor = Cursor {
        kind: "files".into(),
        title: "Private title".into(),
        id: "00000000-0000-0000-0000-000000000001".into(),
    };
    for kind in super::KINDS.into_iter().filter(|k| *k != "chats") {
        let (sql, _) = statement(&lookup(kind, "literal %_!", Some(&cursor), 6).unwrap());
        assert!(
            sql.0.as_str().contains("LOWER(")
                && sql.0.as_str().contains("LIKE")
                && sql.0.as_str().contains("ESCAPE")
                && !sql.0.as_str().contains("strpos(")
        );
        assert!(
            !sql.0.as_str().contains("literal %_!")
                && !sql.0.as_str().contains(&cursor.title)
                && !sql.0.as_str().contains(&cursor.id)
        );
    }
    assert!(lookup("unknown", "", None, 1).is_err());
}
