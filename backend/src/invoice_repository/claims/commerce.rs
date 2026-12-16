//! One event ID for every eligible subscription. Writer and deliveries share
//! the receivable transaction, including its idempotency checks.
use super::{INVALID, PgConnection, Result, STALE};

mod dao;
#[path = "../../commerce_source.rs"]
pub(super) mod source;

pub(super) struct Event {
    source: &'static source::Source,
    kind: &'static str,
    batch: String,
}

impl Event {
    pub(super) async fn begin(
        db: &mut PgConnection,
        source: &'static source::Source,
        reverse: bool,
    ) -> Result<Self> {
        let kind = if reverse {
            source.reverse.ok_or(INVALID)?
        } else {
            source.record
        };
        let batch = dao::begin(
            db,
            source,
            crate::invoice_repository::request_keys::fresh()?,
        )
        .await?;
        local_context!(db,
            "commerce_event" => kind,
            "commerce_query" => source.query,
        )
        .await?;
        Ok(Self {
            source,
            kind,
            batch,
        })
    }
    pub(super) fn command_text(&self) -> &'static str {
        self.source.query
    }
    pub(super) async fn enqueue(self, db: &mut PgConnection, entry: &str) -> Result<()> {
        local_context!(&mut *db, "commerce_entry" => entry).await?;
        dao::enqueue(db, self.kind, &self.batch).await?;
        local_context!(db,
            "commerce_event" => "",
            "commerce_entry" => "",
            "commerce_batch" => "",
            "commerce_query" => "",
        )
        .await?;
        Ok(())
    }
}
