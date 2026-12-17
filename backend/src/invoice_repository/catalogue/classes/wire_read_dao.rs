use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Condition, Expr, ExprTrait, Order, Query, SelectStatement};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) struct Rows(SelectStatement);

impl Rows {
    pub(super) async fn all(self, db: &mut PgConnection) -> Result<Vec<PgRow>, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).fetch_all(db).await
    }

    pub(super) async fn optional(self, db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).fetch_optional(db).await
    }
}

pub(super) fn premium() -> Rows {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(["enabled", "version"])
        .expr_as(text("updated_at"), "updated_at")
        .from(("private", "class_premium"))
        .order_by("name", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(50001);
    Rows(q)
}

pub(super) fn organisation_access(key: &str) -> Rows {
    let mut q = Query::select();
    q.column("id")
        .from(("private", "class_organisations"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .cond_where(
            Condition::any().add(Expr::col("courses").eq(true)).add(
                Condition::all()
                    .add(Expr::col("edition").eq(Expr::Constant("internal".into())))
                    .add(Expr::col("member").eq(true)),
            ),
        );
    Rows(q)
}

fn directory_rows(table: &'static str, key: &str, columns: &[&'static str]) -> Rows {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(columns.iter().copied())
        .from(("private", table))
        .and_where(Expr::col("organisation_id").eq(uuid(key)))
        .limit(50001);
    Rows(q)
}

pub(super) fn series(key: &str) -> Rows {
    directory_rows("class_series", key, &["name"])
}

pub(super) fn entries(key: &str) -> Rows {
    directory_rows("class_entries", key, &["name", "meeting_url"])
}

pub(super) fn contacts(key: &str) -> Rows {
    directory_rows("class_contacts", key, &["name", "email", "phone"])
}

pub(super) fn selected_contact(key: &str) -> Rows {
    let mut q = Query::select();
    q.expr_as(Expr::col(("s", "contact_id")).cast_as("text"), "contact_id")
        .from_as(("private", "class_defaults"), "s")
        .and_where(Expr::col(("s", "organisation_id")).eq(uuid(key)));
    Rows(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn organisation_access_binds_key_and_preserves_grouping() {
        let value = "untrusted-key";
        let (sql, _) = statement(&organisation_access(value).0);
        assert!(!sql.0.contains(value));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains(" OR "));
        assert!(sql.0.contains(" AND "));
    }
}

pub(super) async fn lock_company(
    db: &mut PgConnection,
    shared: bool,
) -> Result<Option<PgRow>, Error> {
    let mut q = Query::select();
    q.column("id").from(("private", "class_write_company"));
    if shared {
        q.lock_shared();
    } else {
        q.lock_exclusive();
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn at_capacity(
    db: &mut sqlx::PgConnection,
    limit: u64,
) -> Result<bool, sqlx::Error> {
    let Some(last) = limit.checked_sub(1) else {
        return Ok(true);
    };
    let (sql, args) = crate::invoice_repository::builder::statement(
        sea_query::Query::select()
            .expr(sea_query::Expr::Constant(1.into()))
            .from(("private", "class_write_classes"))
            .limit(1)
            .offset(last),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

fn create_class_statement(key: &str, name: &str, url: Option<&str>) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};

    let write = Query::insert()
        .into_table(("private", "class_write_classes"))
        .columns(["organisation_id", "name", "meeting_url"])
        .values_panic([
            uuid(key),
            Expr::val(name.to_owned()),
            Expr::val(url.map(str::to_owned)),
        ])
        .returning(Query::returning().exprs([Expr::col("id")]))
        .take();
    let events = business("course_classes", "created", Expr::col(("c", "id")));
    business_write(write, events, None)
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn class_activity_hooks() -> &'static [ActivityHook] {
    use std::sync::LazyLock;

    static SQL: LazyLock<String> = LazyLock::new(|| {
        crate::invoice_repository::activity_dao::wire(create_class_statement("", "", None))
    });
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static DEFAULT_SQL: LazyLock<String> = LazyLock::new(|| {
        crate::invoice_repository::activity_dao::wire(defaults_statement("", None))
    });
    static EDIT_SQL: LazyLock<String> = LazyLock::new(|| {
        crate::invoice_repository::activity_dao::wire(update_defaults_query("", None))
    });
    static DEFAULT_COMMANDS: LazyLock<[&str; 2]> =
        LazyLock::new(|| [DEFAULT_SQL.as_str(), EDIT_SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 2]> = LazyLock::new(|| {
        [
            ("private.course_classes", "id", "all", &*COMMANDS),
            (
                "private.company_dispatch_settings",
                "organisation_id",
                "all",
                &*DEFAULT_COMMANDS,
            ),
        ]
    });
    &*HOOKS
}

pub(super) async fn create_class(
    db: &mut PgConnection,
    key: &str,
    name: &str,
    url: Option<&str>,
) -> Result<(), Error> {
    let (sql, args) = statement(&create_class_statement(key, name, url));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod create_tests {
    use super::*;

    #[test]
    fn class_creation_binds_inputs_and_journals_returned_id() {
        let (sql, _) = statement(&create_class_statement(
            "key",
            "secret name",
            Some("secret url"),
        ));
        let sql = sql.0;
        assert!(!sql.contains("secret name") && !sql.contains("secret url"));
        assert!(sql.contains("RETURNING"));
        assert!(sql.contains("activity.course_classes.created"));
        assert_eq!(sql, class_activity_hooks()[0].3[0]);
        let (nullable, _) = statement(&create_class_statement("key", "name", None));
        assert_eq!(sql, nullable.0);
    }
}

fn defaults_statement(key: &str, selected: Option<&str>) -> sea_query::WithQuery {
    use sea_query::{CommonTableExpression, Func, WithQuery};
    let write = Query::insert()
        .into_table(("private", "class_write_defaults"))
        .columns(["organisation_id", "contact_id"])
        .values_panic([
            uuid(key),
            Expr::val(selected.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
        ])
        .returning(Query::returning().exprs([Expr::col("organisation_id")]))
        .take();
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(write);
    let mut notification = Query::insert();
    notification
        .into_table(("private", "command_transitions"))
        .columns(["actor_id", "action", "resource_id"])
        .select_from(
            Query::select()
                .expr(Func::cust("auth.uid"))
                .expr(Expr::Constant("company.dispatch_contact_changed".into()))
                .expr(Expr::col("organisation_id"))
                .from("changed")
                .take(),
        )
        .expect("fixed transition columns");
    let mut notified = CommonTableExpression::new();
    notified.table_name("notified").query(notification);
    let mut events = Query::insert();
    events
        .into_table(("private", "command_business_activity"))
        .columns(["actor_id", "action", "resource_id", "resource_kind"])
        .select_from(
            Query::select()
                .expr(Func::cust("auth.uid"))
                .expr(Expr::Constant(
                    "activity.company_dispatch_settings.created".into(),
                ))
                .expr(Expr::col("organisation_id"))
                .expr(Expr::Constant("company_dispatch_settings".into()))
                .from("changed")
                .take(),
        )
        .expect("fixed activity columns");
    let mut q = WithQuery::new();
    q.cte(changed).cte(notified).query(events);
    q
}

pub(super) async fn create_defaults(
    db: &mut PgConnection,
    key: &str,
    selected: Option<&str>,
) -> Result<u64, Error> {
    let (sql, args) = statement(&defaults_statement(key, selected));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

fn update_defaults_query(key: &str, selected: Option<&str>) -> sea_query::WithQuery {
    use sea_query::{CommonTableExpression, Func, JoinType};
    let view = "class_write_defaults";
    let id = "organisation_id";
    let write = Query::update()
        .table(("private", view))
        .value(
            "contact_id",
            Expr::val(selected.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
        )
        .and_where(Expr::col(id).eq(uuid(key)))
        .take();
    let mut query = crate::invoice_repository::activity_dao::revised_by(
        write,
        "company_dispatch_settings",
        view,
        id,
        Expr::col(id),
    );
    let a = Expr::col(("c", "contact_id"));
    let b = Expr::col(("previous", "contact_id"));
    let different = a
        .clone()
        .ne(b.clone())
        .or(a.clone().is_null().and(b.clone().is_not_null()))
        .or(a.is_not_null().and(b.is_null()));
    let difference = Query::select()
        .expr(Func::cust("auth.uid"))
        .expr(Expr::Constant("company.dispatch_contact_changed".into()))
        .column(("c", id))
        .from_as("changed", "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", view),
            "previous",
            Expr::col(("c", id)).equals(("previous", id)),
        )
        .and_where(different)
        .take();
    let mut transition = Query::insert();
    transition
        .into_table(("private", "command_transitions"))
        .columns(["actor_id", "action", "resource_id"])
        .select_from(difference)
        .expect("fixed transition projection");
    let mut notified = CommonTableExpression::new();
    notified.table_name("notified").query(transition);
    query.cte(notified);
    query
}
pub(super) async fn update_defaults(
    db: &mut PgConnection,
    key: &str,
    selected: Option<&str>,
) -> Result<bool, Error> {
    let (sql, args) = statement(&update_defaults_query(key, selected));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
#[test]
fn clearing_and_setting_contact_share_the_transition_signature() {
    let sql = statement(&update_defaults_query("org", Some("contact")))
        .0
        .0;
    assert_eq!(sql, class_activity_hooks()[1].3[1]);
    assert!(sql.contains("IS NOT NULL") && sql.contains("company.dispatch_contact_changed"));
}
