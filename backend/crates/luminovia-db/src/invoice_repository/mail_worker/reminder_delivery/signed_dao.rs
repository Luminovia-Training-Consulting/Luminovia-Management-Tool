//! Consent hooks verify the precise registered text of each relay write.
use super::{PgConnection, Result};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::statement;
use sea_query::{
    Expr, ExprTrait, InsertStatement, JoinType, OnConflict, Query, extension::postgres::PgFunc,
};

#[derive(Clone, Copy)]
pub enum RelayChannel {
    Email,
    Push,
}

impl RelayChannel {
    fn insert(self, ids: &[String]) -> InsertStatement {
        let mut read = Query::select();
        read.columns([("n", "id"), ("n", "created_at")])
            .from_as(("private", "relay_due_rows"), "n")
            .and_where(Expr::col(("n", "id")).eq(PgFunc::any(
                Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]"),
            )));
        let mut insert = Query::insert();
        insert.columns(["notification_id", "occurrence_at"]);
        match self {
            Self::Email => {
                insert.into_table(("private", "relay_due_email"));
            }
            Self::Push => {
                insert.into_table(("private", "relay_due_push")).columns([
                    "notification_id",
                    "occurrence_at",
                    "subscription_id",
                    "subscription_generation",
                ]);
                read.columns([("d", "id"), ("d", "consent_generation")])
                    .join_as(
                        JoinType::InnerJoin,
                        ("private", "relay_due_devices"),
                        "d",
                        Expr::col(("d", "notification_id")).equals(("n", "id")),
                    );
            }
        }
        insert
            .select_from_checked(read)
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .take()
    }
    pub fn signature(self) -> &'static str {
        static SQL: std::sync::LazyLock<[String; 2]> = std::sync::LazyLock::new(|| {
            [RelayChannel::Email, RelayChannel::Push].map(|c| statement(&c.insert(&[])).0.0)
        });
        &SQL[self as usize]
    }
}

pub(super) async fn enqueue(
    db: &mut PgConnection,
    emails: &[String],
    devices: &[String],
) -> Result<()> {
    for (channel, ids) in [(RelayChannel::Email, emails), (RelayChannel::Push, devices)] {
        if !ids.is_empty() {
            let (sql, args) = statement(&channel.insert(ids));
            sqlx::query_with(sql, args).execute(&mut *db).await?;
        }
    }
    Ok(())
}
#[test]
fn consent_gate_separates_channels_and_binds_batches() {
    for channel in [RelayChannel::Email, RelayChannel::Push] {
        let (sql, args) = statement(&channel.insert(&["secret".into(), "private".into()]));
        assert_eq!(sql.0, channel.signature());
        assert_eq!(args.0.0.len(), 1);
        assert!(sql.0.contains("notification_id"));
        assert_eq!(
            sql.0.contains("subscription_generation"),
            matches!(channel, RelayChannel::Push)
        );
    }
}
