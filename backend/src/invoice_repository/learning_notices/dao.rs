use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, uuid_set};
use sea_query::{Expr, ExprTrait, OnConflict, Query};
use sqlx::PgConnection;
fn insert(
    recipients_view: &'static str,
    write_view: &'static str,
    selected: Option<&[String]>,
    refresh: Option<String>,
) -> sea_query::InsertStatement {
    let fields = ["user_id", "kind", "resource_id"];
    let mut recipients = Query::select();
    recipients
        .columns(fields)
        .from(("private", recipients_view));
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
        .into_table(("private", write_view))
        .columns(fields)
        .select_from_checked(recipients)
        .on_conflict(conflict)
        .take()
}
pub(super) async fn emit(
    db: &mut PgConnection,
    recipients_view: &'static str,
    write_view: &'static str,
    selected: Option<&[String]>,
    refresh: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&insert(
        recipients_view,
        write_view,
        selected,
        refresh.then(|| jiff::Timestamp::now().to_string()),
    ));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
#[test]
fn assignments_do_not_reset_read_state_and_optional_notices_filter_recipients() {
    let plain = statement(&insert(
        "learning_notice_recipients_assigned",
        "learning_notice_write_assigned",
        None,
        None,
    ))
    .0
    .0;
    assert!(plain.contains("DO NOTHING"));
    assert!(plain.contains(r#""private"."learning_notice_recipients_assigned""#));
    assert!(plain.contains(r#""private"."learning_notice_write_assigned""#));
    let filtered = statement(&insert(
        "learning_notice_recipients_workspace",
        "learning_notice_write_workspace",
        Some(&["student".into()]),
        Some("time-marker".into()),
    ))
    .0
    .0;
    assert!(filtered.contains("ANY") && filtered.contains("DO UPDATE"));
    assert!(!filtered.contains("student") && !filtered.contains("time-marker"));
}
