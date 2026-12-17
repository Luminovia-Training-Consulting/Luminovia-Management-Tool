//! Read projections for calendar invitations on the caller's connection.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, SelectStatement};
use sqlx::PgConnection;

pub(super) async fn manager(db: &mut PgConnection) -> Result<Option<()>, sqlx::Error> {
    let (sql, args) = statement(
        &Query::select()
            .column("id")
            .from(("private", "invite_actor"))
            .and_where(Expr::col("manager"))
            .to_owned(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .map(|_| ()))
}

pub(super) async fn event_end(
    db: &mut PgConnection,
    id: &str,
    version: i32,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        &Query::select()
            .expr_as(text("ends_at"), "ends_at")
            .from(("private", "invite_events"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("version").eq(version))
            .to_owned(),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

fn roster_query(id: &str, version: i32) -> SelectStatement {
    Query::select()
        .columns([
            ("p", "code"),
            ("p", "display_name"),
            ("r", "revision"),
            ("r", "response"),
            ("r", "withdrawn"),
        ])
        .from_as(("private", "invite_roster"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "invite_people"),
            "p",
            Expr::col(("p", "id")).equals(("r", "recipient_id")),
        )
        .and_where(Expr::col(("r", "event_id")).eq(uuid(id)))
        .and_where(Expr::col(("r", "event_version")).eq(version))
        .order_by(("p", "display_name"), Order::Asc)
        .order_by(("p", "code"), Order::Asc)
        .limit(50001)
        .to_owned()
}

pub(super) async fn roster(
    db: &mut PgConnection,
    id: &str,
    version: i32,
) -> Result<Vec<(String, String, i32, String, bool)>, sqlx::Error> {
    let (sql, args) = statement(&roster_query(id, version));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn person(
    db: &mut PgConnection,
    code: &str,
) -> Result<Option<(String, bool, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        &Query::select()
            .expr_as(text("id"), "id")
            .columns(["active", "eligible"])
            .from(("private", "invite_people"))
            .and_where(Expr::col("code").eq(code))
            .to_owned(),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn touch_notice(
    db: &mut PgConnection,
    recipient: &str,
    event: &str,
    at: &str,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "invite_notice"))
            .value(
                "read_at",
                Expr::val(Option::<String>::None)
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .value(
                "created_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("user_id").eq(uuid(recipient)))
            .and_where(Expr::col("resource_id").eq(uuid(event))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn locked_edit(
    db: &mut PgConnection,
    id: &str,
    version: i32,
    recipient: &str,
) -> Result<Option<(i32, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["revision", "withdrawn"])
            .from(("private", "invite_edit"))
            .and_where(Expr::col("event_id").eq(uuid(id)))
            .and_where(Expr::col("event_version").eq(version))
            .and_where(Expr::col("recipient_id").eq(uuid(recipient)))
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn edit_roster(
    db: &mut PgConnection,
    id: &str,
    version: i32,
) -> Result<usize, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("recipient_id")
            .from(("private", "invite_edit"))
            .and_where(Expr::col("event_id").eq(uuid(id)))
            .and_where(Expr::col("event_version").eq(version))
            .limit(100),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?.len())
}

pub(super) async fn locked_reply(
    db: &mut PgConnection,
    id: &str,
    version: i32,
) -> Result<Option<(i32, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["revision", "response"])
            .from(("private", "invite_reply"))
            .and_where(Expr::col("event_id").eq(uuid(id)))
            .and_where(Expr::col("event_version").eq(version))
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn mark_seen(
    db: &mut PgConnection,
    id: &str,
    at: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "invite_seen"))
            .value(
                "read_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("resource_id").eq(uuid(id)))
            .and_where(Expr::col("read_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn invites(
    db: &mut PgConnection,
    now: String,
    event: Option<String>,
    cursor: Option<(String, String)>,
) -> Result<Vec<sqlx::postgres::PgRow>, sqlx::Error> {
    let time = |v: String| Expr::val(v).cast_as("text").cast_as("timestamptz");
    let mut q = Query::select();
    q.expr(Expr::col(("e", "id")).cast_as("text"))
        .columns([
            ("e", "version"),
            ("e", "title"),
            ("e", "time_zone"),
            ("r", "revision"),
            ("r", "response"),
        ])
        .expr(Expr::col(("e", "starts_at")).cast_as("text"))
        .expr(Expr::col(("e", "ends_at")).cast_as("text"))
        .from_as(("private", "invite_roster"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "invite_events"),
            "e",
            Expr::col(("e", "id"))
                .equals(("r", "event_id"))
                .and(Expr::col(("e", "version")).equals(("r", "event_version"))),
        )
        .and_where(Expr::col(("r", "recipient_id")).eq(sea_query::Func::cust("auth.uid")))
        .and_where(Expr::col(("r", "withdrawn")).eq(false))
        .and_where(Expr::col(("e", "ends_at")).gt(time(now)))
        .order_by(("e", "starts_at"), Order::Asc)
        .order_by(("e", "id"), Order::Asc)
        .limit(51);
    if let Some(id) = event {
        q.and_where(Expr::col(("e", "id")).eq(uuid(&id)));
    }
    if let Some((at, id)) = cursor {
        q.and_where(
            Expr::tuple([Expr::col(("e", "starts_at")), Expr::col(("e", "id"))])
                .gt(Expr::tuple([time(at), uuid(&id)])),
        );
    }
    let (s, a) = statement(&q);
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn eligible(
    db: &mut PgConnection,
    id: &str,
    version: i32,
    cursor: Option<(String, String)>,
) -> Result<Vec<(String, String, Option<i32>)>, sqlx::Error> {
    let mut q = Query::select();
    q.columns([("p", "code"), ("p", "display_name"), ("r", "revision")])
        .from_as(("private", "invite_people"), "p")
        .join_as(
            JoinType::LeftJoin,
            ("private", "invite_roster"),
            "r",
            Expr::col(("r", "recipient_id"))
                .equals(("p", "id"))
                .and(Expr::col(("r", "event_id")).eq(uuid(id)))
                .and(Expr::col(("r", "event_version")).eq(version)),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "eligible")))
        .and_where(
            Expr::col(("r", "withdrawn"))
                .is_null()
                .or(Expr::col(("r", "withdrawn"))),
        )
        .order_by(("p", "display_name"), Order::Asc)
        .order_by(("p", "code"), Order::Asc)
        .limit(256);
    if let Some((name, code)) = cursor {
        q.and_where(
            Expr::tuple([Expr::col(("p", "display_name")), Expr::col(("p", "code"))])
                .gt(Expr::tuple([Expr::val(name), Expr::val(code)])),
        );
    }
    let (s, a) = statement(&q);
    sqlx::query_as_with(s, a).fetch_all(db).await
}

fn create_edit_statement(id: &str, version: i32, recipient: &str) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    let write = Query::insert()
        .into_table(("private", "invite_edit"))
        .columns(["event_id", "event_version", "recipient_id", "invited_by"])
        .values_panic([
            uuid(id),
            Expr::val(version),
            uuid(recipient),
            Expr::from(sea_query::Func::cust("auth.uid")),
        ])
        .returning(Query::returning().column("event_id"))
        .take();
    business_write(
        write,
        business(
            "global_event_invitations",
            "created",
            Expr::col(("c", "event_id")),
        ),
        None,
    )
}

pub(super) async fn create_edit(
    db: &mut PgConnection,
    id: &str,
    version: i32,
    recipient: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&create_edit_statement(id, version, recipient));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn invitation_edit_activity_hooks() -> &'static [ActivityHook] {
    use std::sync::LazyLock;
    static SQL: LazyLock<String> = LazyLock::new(|| {
        crate::invoice_repository::activity_dao::wire(create_edit_statement("", 0, ""))
    });
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> = LazyLock::new(|| {
        [(
            "private.global_event_invitations",
            "event_id",
            "all",
            &COMMANDS[..],
        )]
    });
    &HOOKS[..]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roster_binds_event_and_orders_native_columns() {
        let id = "00000000-0000-0000-0000-000000000001";
        let (sql, _) = statement(&roster_query(id, 7));
        assert!(!sql.0.contains(id));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains("$2"));
        assert!(sql.0.contains(r#""p"."display_name" ASC, "p"."code" ASC"#));
    }
}
