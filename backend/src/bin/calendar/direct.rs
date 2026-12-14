//! Independent reads re-authorize the hashed feed capability before and after rendering.
use super::{
    Source, router,
    wire::{self, WireItem},
};
use axum::Router;
use jiff::{SignedDuration, Timestamp};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::time::Duration;

const SAFE_LOGIN: &str = r#"select exists(select from pg_roles r where r.rolname=session_user
 and r.rolcanlogin and current_user=session_user
 and not (r.rolsuper or r.rolinherit or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid)
 and has_table_privilege('private.feed_label','SELECT')
 and has_table_privilege('private.feed_teaching','SELECT')
 and has_table_privilege('private.feed_personal','SELECT')
 and not has_table_privilege('private.calendar_subscriptions','SELECT')
 and not has_table_privilege('private.feed_authorization','SELECT')
 and not has_table_privilege('public.personal_events','SELECT'))"#;

pub(crate) async fn configured(app: Router) -> Result<Router, &'static str> {
    let config = ["SOCKET", "DATABASE", "LOGIN", "PASSWORD_FILE"]
        .map(|key| std::env::var_os(format!("LUMINOVIA_CALENDAR_DB_{key}")));
    if std::env::var_os("LUMINOVIA_CALENDAR_SUPABASE_URL").is_some()
        || std::env::var_os("LUMINOVIA_CALENDAR_SERVICE_ROLE_KEY").is_some()
    {
        return Err("Use the dedicated calendar database reader in the native build");
    }
    if config.iter().all(Option::is_none) {
        return Ok(app);
    }
    let invalid = "Invalid calendar database reader";
    let options = crate::storage::options(config, invalid)?;
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(2))
        .after_connect(|db, _| {
            Box::pin(async move {
                if !sqlx::query_scalar::<_, bool>(SAFE_LOGIN)
                    .fetch_one(db)
                    .await?
                {
                    return Err(sqlx::Error::Protocol("invalid calendar reader".into()));
                }
                Ok(())
            })
        })
        .connect_with(options)
        .await
        .map_err(|_| invalid)?;
    Ok(app.merge(router(Source::Storage(pool))))
}

fn timestamp(raw: &str) -> Option<Timestamp> {
    format!("{}Z", raw.strip_suffix("+00")?.replace(' ', "T"))
        .parse()
        .ok()
}

pub(super) async fn snapshot(pool: &PgPool, hash: &str) -> Option<wire::Snapshot> {
    let mut tx = pool.begin().await.ok()?;
    sqlx::raw_sql("set transaction isolation level repeatable read, read only;set local timezone='UTC';set local datestyle='ISO, YMD';set local statement_timeout='3500ms';set local search_path=pg_catalog;").execute(&mut *tx).await.ok()?;
    sqlx::query("select set_config('luminovia.calendar_hash',$1,true)")
        .bind(hash)
        .execute(&mut *tx)
        .await
        .ok()?;
    let (label, clock): (String, String) =
        sqlx::query_as("select label,transaction_timestamp()::text from private.feed_label")
            .fetch_one(&mut *tx)
            .await
            .ok()?;
    let now = timestamp(&clock)?;
    let from = now.checked_sub(SignedDuration::from_hours(30 * 24)).ok()?;
    let to = now.checked_add(SignedDuration::from_hours(365 * 24)).ok()?;
    let rows=sqlx::query_as::<_,(String,String,String,String,String,String)>(
 "select id::text,title,starts_at::text,ends_at::text,time_zone,'assignment' from private.feed_teaching
 where ends_at>$1::text::timestamptz and starts_at<$2::text::timestamptz
 union all select id::text,title,starts_at::text,ends_at::text,time_zone,'private' from private.feed_personal
 where ends_at>$1::text::timestamptz and starts_at<$2::text::timestamptz limit $3")
 .bind(from.to_string()).bind(to.to_string()).bind(wire::MAX_ITEMS as i64+1).fetch_all(&mut *tx).await.ok()?;
    tx.commit().await.ok()?;
    if rows.len() > wire::MAX_ITEMS {
        return None;
    }
    let mut items = Vec::with_capacity(rows.len());
    for (id, title, start, end, time_zone, kind) in rows {
        let at = timestamp(&start)?;
        items.push((
            at,
            WireItem {
                id,
                title,
                starts_at: at.to_string(),
                ends_at: timestamp(&end)?.to_string(),
                time_zone,
                kind,
            },
        ));
    }
    items.sort_unstable_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.id.cmp(&b.1.id))
            .then_with(|| a.1.kind.cmp(&b.1.kind))
    });
    wire::from_items(label, items.into_iter().map(|(_, item)| item))
}
