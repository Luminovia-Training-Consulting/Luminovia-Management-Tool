//! Permission-scoped notification delivery. Only the closed Notice enum
//! chooses a command view, recipient source and conflict policy.
use super::{Notice, Result, bounded};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, OnConflict, Query, SelectStatement,
    WithQuery,
};
use sqlx::{PgConnection, postgres::PgRow};

fn setting(key: &'static str, value: Expr) -> Expr {
    Func::cust("set_config")
        .arg(key)
        .arg(value)
        .arg(true)
        .into()
}

pub(super) async fn enable_native_notice(
    db: &mut PgConnection,
    origin: &str,
    kind: &str,
    resource: &str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .expr(setting(
                "luminovia.notice_origin",
                Expr::val(origin.to_owned()),
            ))
            .expr(setting("luminovia.notice_kind", Expr::val(kind.to_owned())))
            .expr(setting(
                "luminovia.notice_resource",
                uuid(resource).cast_as("text"),
            ))
            .expr(setting("luminovia.notice_ids", Expr::val("")))
            .expr(setting("luminovia.notice_insert", Expr::val("rust-v1")))
            .from(("private", "reader_installation"))
            .and_where(Expr::col("edition").eq("internal"))
            .and_where(
                Expr::from(Func::cust("pg_catalog.current_user"))
                    .cast_as("text")
                    .eq("authenticated"),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn restrict_to_receipts(db: &mut PgConnection, ids: String) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .expr(setting("luminovia.notice_insert", Expr::val("")))
            .expr(setting("luminovia.notice_ids", Expr::val(ids))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn finish(db: &mut PgConnection) -> Result<()> {
    let mut q = Query::select();
    for key in [
        "luminovia.notice_origin",
        "luminovia.notice_kind",
        "luminovia.notice_resource",
        "luminovia.notice_ids",
    ] {
        q.expr(setting(key, Expr::val("")));
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

enum Conflict {
    Insert,
    Ignore,
    Missing,
    Refresh(String),
}
fn people(ids: &[impl AsRef<str>]) -> SelectStatement {
    let users: Vec<_> = ids.iter().map(|s| s.as_ref().to_owned()).collect();
    let recipients = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(users).cast_as("text[]").cast_as("uuid[]")),
            "person",
        )
        .take();
    Query::select()
        .column(("recipients", "person"))
        .from_subquery(recipients, "recipients")
        .take()
}
fn one(user: &str) -> SelectStatement {
    Query::select().expr(uuid(user)).take()
}
fn group(table: &'static str, field: &'static str) -> SelectStatement {
    Query::select()
        .column(("recipients", field))
        .from_as(("private", table), "recipients")
        .take()
}

pub(super) async fn insert(
    db: &mut PgConnection,
    notice: &Notice<'_>,
    resource: &str,
    selected: Option<&[String]>,
) -> Result<Vec<(String, String)>> {
    use Conflict::*;
    use Notice::*;
    let kind = notice.source().1;
    let recipients = selected.unwrap_or_default();
    let (table, mut source, policy) = match notice {
        Release { people: ids, .. } => (
            "release_write_notices",
            people(selected.unwrap_or(ids)),
            Missing,
        ),
        Closed { user } => ("handoff_close_notice", one(user), Ignore),
        Handoff { people: ids, .. } => ("handoff_write_notices", people(ids), Missing),
        Market { people: ids, .. } => ("swap_write_notices", people(ids), Ignore),
        Appeal => (
            "appeal_write_notifications",
            group("appeal_managers", "id"),
            Missing,
        ),
        AppealDecision { user } => ("appeal_write_notifications", one(user), Insert),
        Reopened { .. } => ("lifecycle_notices", people(recipients), Insert),
        Mention { .. } => (
            "chat_write_notices",
            people(recipients),
            Refresh(jiff::Timestamp::now().to_string()),
        ),
        Chat => ("chat_write_notices", people(recipients), Ignore),
        Reply => (
            "forum_new_notice",
            people(recipients),
            Refresh(jiff::Timestamp::now().to_string()),
        ),
        Feedback { user } => ("cw_assign_notifications", one(user), Insert),
        Broadcast => (
            "assist_edit_notifications",
            group("assist_recipients", "id")
                .and_where(Expr::col("revision_id").eq(uuid(resource)))
                .take(),
            Ignore,
        ),
        Closeout { user } => (
            "progress_make_notice",
            one(user),
            Refresh(super::super::period::write_time()),
        ),
        Task { user } => ("work_edit_notice", one(user), Insert),
        Invitation { user } => ("invite_notice", one(user), Insert),
        Managers { people: ids, .. } => ("receipt_to_manager", people(ids), Missing),
        Teacher { claim, .. } => (
            "receipt_to_teacher",
            group("receipt_teachers", "lecturer_id")
                .and_where(Expr::col("id").eq(uuid(claim)))
                .take(),
            Missing,
        ),
        Invoice { owner, .. } => ("billing_notices", one(owner), Insert),
        Claim(user) => ("allocate_notices", one(user), Insert),
        Contract(user) => ("contract_notice", one(user), Insert),
        Reviewers => (
            "proposal_notifications",
            group("proposal_reviewers", "id"),
            Insert,
        ),
        Client(_) => (
            "proposal_notifications",
            group("proposal_client", "user_id"),
            Insert,
        ),
        Correction(_) => (
            "correct_notify",
            people(&super::batch_dao::correction(db).await?),
            Insert,
        ),
    };
    if matches!(policy, Missing) {
        let field = match notice {
            Appeal => "id",
            Teacher { .. } => "lecturer_id",
            _ => "person",
        };
        let prior = Query::select()
            .column("user_id")
            .from_as(("private", table), "prior")
            .and_where(Expr::col(("prior", "user_id")).equals(("recipients", field)))
            .and_where(Expr::col(("prior", "kind")).eq(kind.to_owned()))
            .and_where(Expr::col(("prior", "resource_id")).eq(uuid(resource)))
            .take();
        source.and_where(Expr::not_exists(prior));
    }
    source.expr(Expr::val(kind.to_owned())).expr(uuid(resource));
    let mut write = Query::insert();
    const COLUMNS: [&str; 3] = ["user_id", "kind", "resource_id"];
    write
        .into_table(("private", table))
        .columns(COLUMNS)
        .select_from(source)
        .expect("recipient, kind and resource");
    let (sql, args) = if let Refresh(now) = policy {
        // Only new rows enter the queue here. Existing rows have their own
        // update hook and are visible in this statement's original snapshot.
        write
            .on_conflict(
                OnConflict::columns(COLUMNS)
                    .value("read_at", Expr::val(None::<String>).cast_as("timestamptz"))
                    .value(
                        "created_at",
                        Expr::val(now).cast_as("text").cast_as("timestamptz"),
                    )
                    .to_owned(),
            )
            .returning(Query::returning().columns(["id", "created_at"]));
        let mut changed = CommonTableExpression::new();
        changed.table_name("changed").query(write);
        let prior = Query::select()
            .column("id")
            .from_as(("private", table), "prior")
            .and_where(Expr::col(("prior", "id")).equals(("changed", "id")))
            .take();
        let rows = Query::select()
            .expr(text("id"))
            .expr(text("created_at"))
            .from("changed")
            .and_where(Expr::not_exists(prior))
            .take();
        statement(WithQuery::new().cte(changed).query(rows))
    } else {
        if matches!(policy, Ignore) {
            write.on_conflict(OnConflict::new().do_nothing().to_owned());
        }
        statement(write.returning(Query::returning().exprs([text("id"), text("created_at")])))
    };
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn facts(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("n", "id")).cast_as("text"), "id")
            .expr_as(Expr::col(("n", "created_at")).cast_as("text"), "created_at")
            .expr_as(Expr::col(("p", "user_id")).is_not_null(), "has_preferences")
            .columns(
                [
                    "events",
                    "invoices",
                    "chat",
                    "forum",
                    "job_updates",
                    "reminders",
                ]
                .map(|c| ("p", c)),
            )
            .columns(["email_enabled", "version", "operational"].map(|c| ("d", c)))
            .from_as(("private", "native_notice_rows"), "n")
            .join_as(
                JoinType::LeftJoin,
                ("private", "native_notice_preferences"),
                "p",
                Expr::col(("p", "user_id")).equals(("n", "user_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "native_notice_delivery"),
                "d",
                Expr::col(("d", "user_id")).equals(("n", "user_id")),
            )
            .limit(50001),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires disposable lum_saved_dao with notice views and one device per recipient"]
async fn notice_refresh_does_not_duplicate_delivery() {
    use crate::invoice_repository::consent_effects::Approved;
    use sqlx::{Connection, postgres::PgConnectOptions};
    let options = PgConnectOptions::new()
        .socket(std::env::var("LUMINOVIA_DAO_FIXTURE_SOCKET").unwrap())
        .database("lum_saved_dao");
    let mut conn = PgConnection::connect_with(&options).await.unwrap();
    let mut db = conn.begin().await.unwrap();
    let key = "00000000-0000-0000-0000-000000000001";
    let recipients = [key.to_owned()];
    let mention = Notice::Mention { people: &[key] };
    let rows = insert(&mut db, &mention, key, Some(&recipients))
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    let id = &rows[0].0;
    let (sql, args) = statement(
        Query::update()
            .table(("private", "chat_write_notices"))
            .value(
                "read_at",
                Expr::val(rows[0].1.clone())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    sqlx::query_with(sql, args).execute(&mut *db).await.unwrap();
    for incoming in [mention, Notice::Chat] {
        assert!(
            insert(&mut db, &incoming, key, Some(&recipients))
                .await
                .unwrap()
                .is_empty()
        );
    }
    let (sql, args) = statement(
        Query::select()
            .column("read_at")
            .from(("private", "chat_write_notices"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("read_at").is_null()),
    );
    assert!(
        sqlx::query_with(sql, args)
            .fetch_optional(&mut *db)
            .await
            .unwrap()
            .is_some()
    );
    restrict_to_receipts(&mut db, id.clone()).await.unwrap();
    for _ in 0..2 {
        super::batch_dao::queue(
            &mut db,
            Approved {
                email: vec![id.clone()],
                push: vec![id.clone()],
            },
            None,
        )
        .await
        .unwrap();
    }
    for table in ["native_notice_email", "native_notice_push"] {
        let (sql, args) = statement(
            Query::select()
                .expr(text("notification_id"))
                .from(("private", table))
                .and_where(Expr::col("notification_id").eq(uuid(id))),
        );
        assert_eq!(
            sqlx::query_with(sql, args)
                .fetch_all(&mut *db)
                .await
                .unwrap()
                .len(),
            1
        );
    }
    finish(&mut db).await.unwrap();
    db.rollback().await.unwrap();
}
