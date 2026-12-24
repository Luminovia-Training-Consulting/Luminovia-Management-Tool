//! Request-scoped academy access. No caller supplies a query or relation name.
use super::{DENIED, PgConnection, Relation, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, Func, Query};

pub(super) struct Identity {
    pub id: String,
    pub expires_at: String,
    pub operational: bool,
    pub participant: bool,
    pub courses: bool,
    pub jobs: bool,
    pub administrator: bool,
    pub admin: bool,
}
pub(super) async fn identity(db: &mut PgConnection) -> Result<Identity> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("expires_at"))
            .columns([
                "operational",
                "participant",
                "courses",
                "jobs",
                "administrator",
                "admin",
            ])
            .from(("private", "academy_actor")),
    );
    let (id, expires_at, operational, participant, courses, jobs, administrator, admin) =
        sqlx::query_as_with(sql, args)
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    Ok(Identity {
        id,
        expires_at,
        operational,
        participant,
        courses,
        jobs,
        administrator,
        admin,
    })
}

pub(super) async fn target(db: &mut PgConnection, key: &'static str, id: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select().expr(
            Func::cust("set_config")
                .arg(key)
                .arg(id.to_owned())
                .arg(true),
        ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn kinds(db: &mut PgConnection, relation: Relation) -> Result<Vec<String>> {
    let name = match relation {
        Relation::Publication => "academy_publication_rows",
        Relation::StaffChat => "academy_staff_chat_facts",
    };
    // A fourth marker always indicates duplicate or invalid input.
    let (sql, args) = statement(
        Query::select()
            .column("kind")
            .from(("private", name))
            .limit(4),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

pub(in crate::invoice_repository) async fn session_count(db: &mut PgConnection) -> Result<u64> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val(1_i32))
            .from(("private", "academy_support_sessions")),
    );
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    let mut count = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        row?;
        count += 1;
    }
    Ok(count)
}
