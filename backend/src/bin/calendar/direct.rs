//! Independent reads re-authorize the hashed feed capability before and after rendering.
use super::{Source, router, wire};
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

pub(super) async fn snapshot(pool: &PgPool, hash: &str) -> Option<wire::Snapshot> {
    let mut tx = pool
        .begin_with("begin isolation level repeatable read, read only")
        .await
        .ok()?;
    // One prepared round trip configures the snapshot. All settings expire
    // with the transaction, including the caller-specific token digest.
    sqlx::query(
        "select pg_catalog.set_config('timezone','UTC',true),
                pg_catalog.set_config('datestyle','ISO, YMD',true),
                pg_catalog.set_config('statement_timeout','3500ms',true),
                pg_catalog.set_config('search_path','pg_catalog',true),
                pg_catalog.set_config('luminovia.calendar_hash',$1,true)",
    )
    .bind(hash)
    .execute(&mut *tx)
    .await
    .ok()?;
    let (label, clock): (String, String) =
        sqlx::query_as("select label,transaction_timestamp()::text from private.feed_label")
            .fetch_one(&mut *tx)
            .await
            .ok()?;
    let now: Timestamp = wire::utc(clock)?.parse().ok()?;
    let from = now.checked_sub(SignedDuration::from_hours(30 * 24)).ok()?;
    let to = now.checked_add(SignedDuration::from_hours(365 * 24)).ok()?;
    let rows = sqlx::query_as::<_, wire::FeedRow>(
        "select id::text,title,starts_at::text,ends_at::text,time_zone,false from private.feed_teaching
         where ends_at>$1::text::timestamptz and starts_at<$2::text::timestamptz
         union all select id::text,title,starts_at::text,ends_at::text,time_zone,true from private.feed_personal
         where ends_at>$1::text::timestamptz and starts_at<$2::text::timestamptz limit $3",
    )
    .bind(from.to_string())
    .bind(to.to_string())
    .bind(wire::MAX_ITEMS as i64 + 1)
    .fetch_all(&mut *tx)
    .await
    .ok()?;
    tx.commit().await.ok()?;
    wire::from_rows(label, rows)
}

/// Native database evidence is opt-in and limited to a separately provisioned,
/// disposable database with a dedicated restricted login. The fixed database,
/// login and explicit acknowledgement are checked before opening any socket;
/// an enabled run then proves the grant boundary and both active and revoked
/// capability behavior against the same read-only snapshot implementation.
#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_ACK: &str = "I_UNDERSTAND_DISPOSABLE_CALENDAR_FIXTURE";
    const FIXTURE_SOCKET: &str = "/tmp/luminovia-calendar-direct-fixture";
    const FIXTURE_DATABASE: &str = "luminovia_calendar_direct_fixture";
    const FIXTURE_LOGIN: &str = "luminovia_calendar_direct_reader";
    const FIXTURE_LABEL: &str = "Native direct fixture";
    const FIXTURE_ASSIGNMENT: &str = "20000000-0000-4000-8000-000000000001";
    const FIXTURE_EVENT_TITLE: &str = "Native fixture assignment";

    /// Validate every target identifier and the operator acknowledgement before
    /// invoking the shared credential loader or attempting a database connect.
    fn fixture_config() -> [Option<std::ffi::OsString>; 4] {
        assert_eq!(
            std::env::var("LUMINOVIA_CALENDAR_DIRECT_FIXTURE_ACK").as_deref(),
            Ok(FIXTURE_ACK),
            "native direct-reader evidence requires explicit disposable-fixture acknowledgement"
        );
        let config = ["SOCKET", "DATABASE", "LOGIN", "PASSWORD_FILE"]
            .map(|key| std::env::var_os(format!("LUMINOVIA_CALENDAR_DB_{key}")));
        assert_eq!(
            config[0].as_deref(),
            Some(std::ffi::OsStr::new(FIXTURE_SOCKET)),
            "native direct-reader evidence only permits its dedicated fixture socket"
        );
        assert_eq!(
            config[1].as_deref(),
            Some(std::ffi::OsStr::new(FIXTURE_DATABASE)),
            "native direct-reader evidence only permits its fixed disposable database"
        );
        assert_eq!(
            config[2].as_deref(),
            Some(std::ffi::OsStr::new(FIXTURE_LOGIN)),
            "native direct-reader evidence only permits its dedicated restricted login"
        );
        config
    }

    /// Require fixture-only bearer tokens and hash them locally so neither raw
    /// capabilities nor token hashes need to be recorded in database logs.
    fn fixture_token(name: &str) -> String {
        let token = std::env::var(name).unwrap_or_else(|_| panic!("{name} is required"));
        assert!(
            token.len() == 64
                && token
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
            "{name} must be a lowercase 256-bit fixture token"
        );
        token
    }

    /// Exercise the actual direct-reader path only when explicitly invoked with
    /// an isolated fixture. It verifies both the restricted privilege boundary
    /// and token reauthorization without creating, changing or deleting rows.
    #[tokio::test]
    #[ignore = "requires the explicitly acknowledged disposable native calendar fixture"]
    async fn native_reader_accepts_only_feed_views_and_rechecks_revoked_tokens() {
        let config = fixture_config();
        let active_token = fixture_token("LUMINOVIA_CALENDAR_DIRECT_ACTIVE_TOKEN");
        let revoked_token = fixture_token("LUMINOVIA_CALENDAR_DIRECT_REVOKED_TOKEN");
        assert!(
            active_token != revoked_token,
            "active and revoked fixture capabilities must differ"
        );
        let active_hash = super::super::token_hash(&active_token);
        let revoked_hash = super::super::token_hash(&revoked_token);

        let options = crate::storage::options(config, "Invalid disposable calendar fixture")
            .expect("fixture connection settings must pass the shared credential checks");
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .after_connect(|db, _| {
                Box::pin(async move {
                    if !sqlx::query_scalar::<_, bool>(SAFE_LOGIN)
                        .fetch_one(db)
                        .await?
                    {
                        return Err(sqlx::Error::Protocol(
                            "disposable calendar fixture login is not restricted".into(),
                        ));
                    }
                    Ok(())
                })
            })
            .connect_with(options)
            .await
            .expect("connect only to the explicitly selected disposable fixture");

        let identity: (String, String) =
            sqlx::query_as("select current_database(), session_user::text")
                .fetch_one(&pool)
                .await
                .expect("read fixture connection identity");
        assert_eq!(identity.0, FIXTURE_DATABASE);
        assert_eq!(identity.1, FIXTURE_LOGIN);

        let denied = sqlx::query("select id from public.personal_events limit 1")
            .fetch_optional(&pool)
            .await
            .expect_err("restricted calendar login must not read the base personal-events table");
        assert_eq!(
            denied
                .as_database_error()
                .and_then(|error| error.code())
                .as_deref(),
            Some("42501"),
            "the direct denial must be PostgreSQL insufficient_privilege"
        );

        let active = snapshot(&pool, &active_hash)
            .await
            .expect("pre-seeded active capability must produce a snapshot");
        let rendered = active
            .render(super::super::now_millis().expect("system time must be after the Unix epoch"))
            .expect("active fixture snapshot must render");
        assert!(rendered.contains(&format!("X-WR-CALNAME:{FIXTURE_LABEL}")));
        assert!(rendered.contains(&format!(
            "UID:assignment.{FIXTURE_ASSIGNMENT}@luminovia.org"
        )));
        assert!(rendered.contains(&format!("SUMMARY:{FIXTURE_EVENT_TITLE}")));

        // The real route repeats the independent direct snapshot and returns
        // the feed only while its capability remains active.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind fixture-only loopback HTTP listener");
        let address = listener.local_addr().unwrap();
        let app = super::super::router(super::super::Source::Storage(pool.clone()));
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("build fixture loopback HTTP client");
        let response = client
            .get(format!(
                "http://{address}{}?token={active_token}",
                super::super::ROUTE
            ))
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .expect("request active fixture feed");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let body = response.text().await.unwrap();
        assert!(body.contains(&format!("SUMMARY:{FIXTURE_EVENT_TITLE}")));

        let response = client
            .get(format!(
                "http://{address}{}?token={revoked_token}",
                super::super::ROUTE
            ))
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .expect("request revoked fixture feed");
        assert_eq!(response.status(), reqwest::StatusCode::NOT_FOUND);
        assert_eq!(response.text().await.unwrap(), "calendar_unavailable");
        server.abort();
        let _ = server.await;

        assert!(
            snapshot(&pool, &revoked_hash).await.is_none(),
            "pre-seeded revoked capability must not produce a stale snapshot"
        );
        pool.close().await;
    }
}
