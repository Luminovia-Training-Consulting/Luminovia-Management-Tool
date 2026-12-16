//! Compile both reads against one projection. The signing secret is never
//! selected during polling and is scoped to the current transaction's lease.
use super::{PgConnection, PgRow, Reference, Result};
use sqlx::{Row, ValueRef};

macro_rules! facts {
    () => { "select organisation_id::text company,destination,integration_version,key_version,purpose,
      subscription_revoked,key_revoked,organisation_archived,
      expires_at::text expiry,issuer_active,issuer_staff,academy_admin,email_confirmed_at,
      accounting_issuer,accounting_read,accounting_staff,linked_invoice,
      linked_run,run_archived,published,edition,platform_lms,premium_enabled,activation,
      version,webhook_access_epoch,premium_version,release_commit,licensed_release,academy_release_commit,modules::text parts,
      starts_at::text start,licence_end::text end_at,event_id::text,event_type,invoice_id::text invoice,course_id::text course,
      occurred_at::text occurrence,id::text delivery,available_at::text ready, attempts
   from private.webhook_facts" };
}

pub(super) fn present(row: &PgRow, column: &str) -> Result<bool> {
    Ok(!row.try_get_raw(column)?.is_null())
}

pub(super) async fn page(
    db: &mut PgConnection,
    ready: &str,
    earliest: &str,
    companies: &[String],
    aliases: &[String],
    cursor: Option<&(String, String)>,
) -> Result<Vec<PgRow>> {
    const PAGE:&str = concat!(facts!(), " where available_at<=$1::text::timestamptz and occurred_at>=$2::text::timestamptz and attempts<5
      and (organisation_id,destination) in(select * from unnest($3::text[]::uuid[],$4::text[]))
      and ($5::text is null or (available_at,id)>($5::text::timestamptz,$6::text::uuid))
      order by available_at,id limit 64");
    Ok(sqlx::query(PAGE)
        .bind(ready)
        .bind(earliest)
        .bind(companies)
        .bind(aliases)
        .bind(cursor.map(|c| &c.0))
        .bind(cursor.map(|c| &c.1))
        .fetch_all(db)
        .await?)
}

pub(super) async fn signing_record(db: &mut PgConnection, p: &Reference) -> Result<Option<PgRow>> {
    sqlx::query("select set_config('luminovia.webhook_id',$1,true),set_config('luminovia.webhook_lease',$2,true)")
        .bind(&p.p_id).bind(&p.p_token).execute(&mut *db).await?;
    const RECORD: &str = concat!(
        "select * from (",
        facts!(),
        ") f join private.webhook_secret k on k.id=f.delivery::uuid"
    );
    Ok(sqlx::query(RECORD).fetch_optional(db).await?)
}
