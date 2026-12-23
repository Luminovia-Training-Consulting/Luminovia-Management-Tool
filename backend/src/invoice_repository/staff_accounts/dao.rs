use super::{BAD, PgConnection, PgRow, Result};
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, uuid},
};
use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, Order, Query, WithQuery};
use sqlx::Row;
use std::sync::LazyLock;
fn filter(user: Option<&str>, code: Option<String>, folded: String) -> Expr {
    if let Some(user) = user {
        return Expr::col("id").eq(uuid(user));
    }
    if let Some(code) = code {
        return Expr::col("luminovia_user_id").eq(code);
    }
    let contains = |column: &'static str| {
        Expr::from(
            Func::cust("strpos")
                .arg(Func::lower(Expr::col(column)))
                .arg(folded.clone()),
        )
        .gt(0)
    };
    if folded.is_empty() {
        Expr::Constant(true.into())
    } else {
        contains("display_name").or(contains("email"))
    }
}
pub(super) async fn directory(
    db: &mut PgConnection,
    user: Option<&str>,
    code: Option<String>,
    folded: String,
    limit: i32,
    offset: i32,
) -> Result<(i64, Vec<(PgRow, Vec<String>)>)> {
    let predicate = filter(user, code, folded);
    let (s, a) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", "staff_accounts_people"))
            .and_where(predicate.clone()),
    );
    let mut rows = sqlx::query_with(s, a).fetch(&mut *db);
    let mut total = 0_i64;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        row?;
        total += 1;
    }
    drop(rows);
    if i64::from(offset) >= total {
        return Ok((total, Vec::new()));
    }
    // Page users before joining roles. A multi-role account occupies one slot.
    let page = Query::select()
        .columns([
            "id",
            "luminovia_user_id",
            "active",
            "display_name",
            "locale",
            "time_zone",
            "created_at",
            "email",
            "setup_pending",
            "email_confirmed_at",
            "last_sign_in_at",
            "invite_status",
            "invite_sent_at",
        ])
        .from(("private", "staff_accounts_people"))
        .and_where(predicate)
        .order_by("display_name", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(limit as u64)
        .offset(offset as u64)
        .take();
    let (s, a) = statement(
        Query::select()
            .expr_as(Expr::col(("p", "id")).cast_as("text"), "id")
            .columns([
                "luminovia_user_id",
                "active",
                "display_name",
                "locale",
                "time_zone",
                "email",
                "setup_pending",
                "invite_status",
            ])
            .expr_as(Expr::col(("p", "created_at")).cast_as("text"), "created_at")
            .expr_as(
                Expr::col(("p", "email_confirmed_at")).cast_as("text"),
                "email_confirmed_at",
            )
            .expr_as(
                Expr::col(("p", "last_sign_in_at")).cast_as("text"),
                "last_sign_in_at",
            )
            .expr_as(
                Expr::col(("p", "invite_sent_at")).cast_as("text"),
                "invite_sent_at",
            )
            .expr_as(Expr::col(("r", "role")).cast_as("text"), "role")
            .from_subquery(page, "p")
            .join_as(
                JoinType::LeftJoin,
                ("private", "staff_accounts_roles"),
                "r",
                Expr::col(("p", "id")).equals(("r", "user_id")),
            )
            .order_by(("p", "display_name"), Order::Asc)
            .order_by(("p", "id"), Order::Asc)
            .order_by(("r", "role"), Order::Asc),
    );
    let mut output: Vec<(PgRow, Vec<String>)> = Vec::new();
    for row in sqlx::query_with(s, a).fetch_all(db).await? {
        let role = row.try_get::<Option<String>, _>("role")?;
        if let Some((last, roles)) = output.last_mut()
            && last.try_get::<&str, _>("id")? == row.try_get::<&str, _>("id")?
        {
            roles.extend(role);
        } else {
            output.push((row, role.into_iter().collect()));
        }
    }
    Ok((total, output))
}
fn membership_query(user: &str, org: &str, removed: Option<String>, create: bool) -> WithQuery {
    let value = Expr::val(removed).cast_as("text").cast_as("timestamptz");
    let table = "client_organisation_memberships";
    let view = "staff_accounts_memberships";
    let target = Expr::col(("c", "organisation_id"));
    if create {
        let q = Query::insert()
            .into_table(("private", view))
            .columns(["user_id", "organisation_id", "removed_at"])
            .values_panic([uuid(user), uuid(org), value])
            .returning_col("organisation_id")
            .take();
        business_write(q, business(table, "created", target), None)
    } else {
        let q = Query::update()
            .table(("private", view))
            .value("removed_at", value)
            .and_where(Expr::col("user_id").eq(uuid(user)))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .returning_all()
            .take();
        let mut events = business(table, "updated", target);
        events.join_as(
            JoinType::LeftJoin,
            ("private", view),
            "old",
            Expr::col(("old", "user_id"))
                .equals(("c", "user_id"))
                .and(Expr::col(("old", "organisation_id")).equals(("c", "organisation_id"))),
        );
        let old = Expr::col(("old", "removed_at"));
        let new = Expr::col(("c", "removed_at"));
        events.and_where(
            Expr::col(("old", "user_id"))
                .is_null()
                .or(old.clone().ne(new.clone()))
                .or(old.is_null().ne(new.is_null())),
        );
        business_write(
            q,
            events,
            Some(Query::select().expr(Expr::Constant(1.into())).take()),
        )
    }
}
pub(super) async fn membership(
    db: &mut PgConnection,
    user: &str,
    org: &str,
    remove: bool,
) -> Result<()> {
    let mut q = Query::select();
    q.column("id")
        .from(("private", "staff_accounts_company"))
        .lock(LockType::Share);
    if !remove {
        q.and_where(Expr::col("archived_at").is_null());
    }
    let (s, a) = statement(&q);
    sqlx::query_with(s, a)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let removed = remove.then(|| jiff::Timestamp::now().to_string());
    let (s, a) = statement(&membership_query(user, org, removed.clone(), false));
    if sqlx::query_with(s, a)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        let (s, a) = statement(&membership_query(user, org, removed, true));
        sqlx::query_with(s, a).execute(db).await?;
    }
    Ok(())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn account_membership_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 2]> =
        LazyLock::new(|| [false, true].map(|create| wire(membership_query("", "", None, create))));
    static LIST: LazyLock<[&str; 2]> = LazyLock::new(|| [&SQL[0], &SQL[1]]);
    static HOOKS: LazyLock<[Hook; 1]> = LazyLock::new(|| {
        [(
            "public.client_organisation_memberships",
            "organisation_id",
            "all",
            &*LIST,
        )]
    });
    &*HOOKS
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removal_and_restoration_share_one_fingerprint() {
        for (i, create) in [false, true].into_iter().enumerate() {
            assert_eq!(
                wire(membership_query(
                    "user",
                    "company",
                    Some("time".into()),
                    create
                )),
                account_membership_hooks()[0].3[i]
            );
        }
    }
    #[test]
    fn identifiers_never_fall_back_to_name_matches() {
        let sql = |predicate| {
            statement(Query::select().column("id").and_where(predicate))
                .0
                .0
        };
        assert!(!sql(filter(Some("key"), None, "key".into())).contains("display_name"));
        assert!(!sql(filter(None, Some("LV-1234".into()), "name".into())).contains("email"));
        let search = sql(filter(None, None, "D'Angelo".into()));
        assert!(search.contains("display_name") && search.contains("email"));
        assert!(!search.contains("D'Angelo"));
    }
}
