//! One event ID for every eligible subscription. Writer and deliveries share
//! the receivable transaction, including its idempotency checks.
use super::{INVALID, PgConnection, Result, STALE};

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
        let batch:String=sqlx::query_scalar(
            "select set_config('luminovia.commerce_batch',$5,true)
             from private.receivable_actor where route in ($1,$2) and current_user='authenticated'::name and pg_trigger_depth()=0
             and exists(select from pg_catalog.pg_trigger t where t.tgrelid=to_regclass($3)
             and t.tgname=('company_accounting_webhook_'||$4) and t.tgenabled='O'
             and starts_with(obj_description(t.oid,'pg_trigger'),'Luminovia Rust '||t.tgname::text||' '||session_user::text||' v1 '))")
            .bind(source.route).bind(source.alternate).bind(source.table).bind(source.name).bind(crate::invoice_repository::request_keys::fresh()?).fetch_optional(&mut *db).await?.ok_or(STALE)?;
        sqlx::query("select set_config('luminovia.commerce_event',$1,true),set_config('luminovia.commerce_query',$2,true)").bind(kind).bind(source.query).execute(db).await?;
        Ok(Self {
            source,
            kind,
            batch,
        })
    }
    pub(super) fn query(&self) -> &'static str {
        self.source.query
    }
    pub(super) async fn enqueue(self, db: &mut PgConnection, entry: &str) -> Result<()> {
        sqlx::query("select set_config('luminovia.commerce_entry',$1,true)")
            .bind(entry)
            .execute(&mut *db)
            .await?;
        let invoice: String = sqlx::query_scalar(
            "select invoice_id::text from private.commerce_entry where event_type=$1",
        )
        .bind(self.kind)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(STALE)?;
        // A single subscription snapshot avoids a gap between selecting the
        // recipients and queuing their deliveries. No recipient cap or secrets.
        sqlx::query("insert into private.commerce_deliveries(event_id,subscription_id,invoice_id,event_type)
             select $1::text::uuid,subscription_id,$2::text::uuid,$3 from private.commerce_eligible")
             .bind(&self.batch).bind(invoice).bind(self.kind).execute(&mut *db).await?;
        sqlx::query("select set_config('luminovia.commerce_event','',true),set_config('luminovia.commerce_entry','',true),set_config('luminovia.commerce_batch','',true),set_config('luminovia.commerce_query','',true)")
            .execute(db).await?;
        Ok(())
    }
}
