//! Storage writes for staff-accepted assignment corrections.
//! The caller owns the transaction and the surrounding authorization and version checks.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::PgConnection;

/// Record the financial split using the original decimal strings and database casts.
pub(super) async fn ledger(
    db: &mut PgConnection,
    amendment: &str,
    claim: &str,
    organisation: &str,
    currency: &str,
    amounts: [String; 7],
) -> Result<(), sqlx::Error> {
    let mut values = vec![
        uuid(amendment),
        uuid(claim),
        uuid(organisation),
        Expr::val(currency.to_owned()),
    ];
    values.extend(
        amounts
            .into_iter()
            .map(|value| Expr::val(value).cast_as("text").cast_as("numeric")),
    );
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "correct_ledger"))
            .columns([
                "amendment_id",
                "claim_id",
                "organisation_id",
                "currency",
                "gross_amount",
                "gross_total_amount",
                "lecturer_net_amount",
                "lecturer_net_total_amount",
                "platform_amount",
                "platform_total_amount",
                "platform_percent",
            ])
            .values_panic(values),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

/// Record the readiness event under the transaction's authenticated actor.
pub(super) async fn ready_event(
    db: &mut PgConnection,
    run: &str,
    details: String,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "correct_ready_events"))
            .columns(["course_run_id", "actor_id", "action", "details"])
            .values_panic([
                uuid(run),
                Func::cust("auth.uid").into(),
                Expr::Constant("assignment_amendment".into()),
                Expr::val(details).cast_as("text").cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

/// Record the staff correction event with its original previous version.
pub(super) async fn event(
    db: &mut PgConnection,
    key: &str,
    reason: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "correct_events"))
            .columns([
                "change_id",
                "actor_id",
                "action",
                "note",
                "previous_version",
            ])
            .values_panic([
                uuid(key),
                Func::cust("auth.uid").into(),
                Expr::Constant("apply_staff_direct".into()),
                Expr::val(reason.to_owned()),
                Expr::Constant(1.into()),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

/// Store the replay receipt with the freshly generated request key.
pub(super) async fn operation(
    db: &mut PgConnection,
    request: &str,
    payload: String,
    key: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "correct_operations"))
            .columns(["actor_id", "request_id", "payload", "result"])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(request),
                Expr::val(payload).cast_as("text").cast_as("jsonb"),
                uuid(key),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
