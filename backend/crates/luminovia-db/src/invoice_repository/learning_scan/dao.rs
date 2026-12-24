use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn service(db: &mut PgConnection) -> sqlx::Result<bool> {
    let (sql, args) = statement(
        Query::select().expr(
            Expr::from(Func::cust("pg_catalog.current_user"))
                .cast_as("text")
                .eq("service_role")
                .and(
                    Expr::from(
                        Func::cust("pg_catalog.current_setting")
                            .arg("role")
                            .arg(true),
                    )
                    .eq("service_role"),
                ),
        ),
    );
    Ok(sqlx::query_scalar_with::<_, Option<bool>, _>(sql, args)
        .fetch_one(db)
        .await?
        == Some(true))
}

pub(super) fn versions(
    db: &mut PgConnection,
) -> std::pin::Pin<Box<dyn futures_core::Stream<Item = sqlx::Result<PgRow>> + Send + '_>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["kind", "revision"])
            .expr(text("attempt_id"))
            .column("review")
            .from(("private", "learning_worker_window_versions")),
    );
    sqlx::query_with(sql, args).fetch(db)
}

pub(super) async fn admission(db: &mut PgConnection) -> sqlx::Result<Option<PgRow>> {
    let mut q = Query::select()
        .expr_as(text("w"), "snapshot")
        .expr_as(Expr::col("assignment_id").is_not_null(), "graded")
        .column("is_exam")
        .from_as(("private", "learning_worker_window"), "w")
        .take();
    for field in ["base_due", "team_due", "extension", "starts_at", "ends_at"] {
        q.expr_as(text(field), field);
    }
    q.columns([
        "base_limit",
        "team_limit",
        "attempt_no",
        "review_state",
        "extra_minutes",
        "required",
        "submitted",
        "enabled",
    ])
    .expr_as(Expr::col("published_at").is_not_null(), "published");
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

use super::policy::Scope;
use sea_query::{LockType, Order, SelectStatement};

const INSTALLATION: &[&str] = &["learning_worker_installation", "learning_worker_platform"];
const PERSON: &[&str] = &[
    "learning_worker_identity",
    "learning_worker_profile",
    "learning_worker_roles",
];
const COURSE: &[&str] = &[
    "learning_worker_course",
    "learning_worker_company",
    "learning_worker_premium",
];
const TARGET: &[&str] = &[
    "learning_worker_client",
    "learning_worker_participant",
    "learning_worker_enrolment",
    "learning_worker_room",
    "learning_worker_member",
    "learning_worker_session",
    "learning_worker_portfolio",
    "learning_worker_h5p",
    "learning_worker_scorm",
    "learning_worker_submission",
    "learning_worker_academy",
];

fn sequence(scope: Scope) -> impl Iterator<Item = &'static str> {
    let (a, b) = if scope == Scope::Academy {
        (PERSON, COURSE)
    } else {
        (COURSE, PERSON)
    };
    [INSTALLATION, a, b, TARGET].into_iter().flatten().copied()
}
fn row_lock(view: &'static str) -> SelectStatement {
    let mut q = Query::select()
        .expr(Expr::val(1))
        .from(("private", view))
        .take();
    if view == "learning_worker_roles" {
        q.order_by("role", Order::Asc);
    }
    q.lock(if view == "learning_worker_course" {
        LockType::NoKeyUpdate
    } else {
        LockType::Share
    });
    q
}
pub(super) async fn lock(db: &mut PgConnection, scope: Scope) -> sqlx::Result<()> {
    // Match reservation order. Keep statement snapshots separate so a wait
    // on one relation cannot hide changes to a subsequent permission check.
    for view in sequence(scope) {
        let (sql, args) = statement(&row_lock(view));
        sqlx::query_with(sql, args).execute(&mut *db).await?;
    }
    Ok(())
}
#[test]
fn scan_locks_follow_the_matching_reservation_order() {
    for scope in [Scope::Academy, Scope::Submission, Scope::Learning] {
        let views = sequence(scope).collect::<Vec<_>>();
        assert_eq!(views.len(), 19);
        assert_eq!(
            views
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            19
        );
        assert_eq!(&views[..2], INSTALLATION);
        assert_eq!(
            &views[2..5],
            if scope == Scope::Academy {
                PERSON
            } else {
                COURSE
            }
        );
        assert_eq!(&views[8..], TARGET);
        for view in views {
            let (sql, _) = statement(&row_lock(view));
            assert!(sql.0.ends_with(if view == "learning_worker_course" {
                "FOR NO KEY UPDATE"
            } else {
                "FOR SHARE"
            }));
            assert_eq!(sql.0.contains("ORDER BY"), view == "learning_worker_roles");
        }
    }
}
