use crate::invoice_repository::builder::{statement, uuid_set};
use sea_query::{Expr, ExprTrait, OnConflict, Query};
use sqlx::PgConnection;
fn insert(selected: Option<&[String]>, refresh: Option<String>) -> sea_query::InsertStatement {
    let fields = ["user_id", "kind", "resource_id"];
    let mut recipients = Query::select();
    recipients
        .columns(fields)
        .from(("private", "learning_notice_recipients"));
    if let Some(ids) = selected {
        recipients.and_where(uuid_set("user_id", ids));
    }
    let conflict = match refresh {
        None => OnConflict::new().do_nothing().to_owned(),
        Some(stamp) => OnConflict::columns(fields)
            .value("read_at", Expr::null())
            .value(
                "created_at",
                Expr::val(stamp).cast_as("text").cast_as("timestamptz"),
            )
            .to_owned(),
    };
    Query::insert()
        .into_table(("private", "learning_notice_write"))
        .columns(fields)
        .select_from(recipients)
        .expect("fixed projection")
        .on_conflict(conflict)
        .take()
}
pub(super) async fn emit(
    db: &mut PgConnection,
    selected: Option<&[String]>,
    refresh: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&insert(
        selected,
        refresh.then(|| jiff::Timestamp::now().to_string()),
    ));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
#[test]
fn assignments_do_not_reset_read_state_and_optional_notices_filter_recipients() {
    let plain = statement(&insert(None, None)).0.0;
    assert!(plain.contains("DO NOTHING"));
    let filtered = statement(&insert(
        Some(&["student".into()]),
        Some("time-marker".into()),
    ))
    .0
    .0;
    assert!(filtered.contains("ANY") && filtered.contains("DO UPDATE"));
    assert!(!filtered.contains("student") && !filtered.contains("time-marker"));
}
