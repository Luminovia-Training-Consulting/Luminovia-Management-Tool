#[path = "mail_worker/config.rs"]
mod config;
#[path = "mail_worker/config_writes.rs"]
mod config_writes;
#[path = "mail_worker/credentials.rs"]
mod credentials;
#[path = "mail_worker/delivery_writes.rs"]
mod delivery_writes;
#[path = "mail_worker/preparation.rs"]
mod preparation;
#[path = "mail_worker/reminder_channels.rs"]
mod reminder_channels;
#[path = "mail_worker/reminder_delivery.rs"]
mod reminder_delivery;
#[path = "mail_worker/reminder_outbox.rs"]
mod reminder_outbox;
#[path = "mail_worker/reminders.rs"]
mod reminders;
#[path = "mail_worker/scope.rs"]
mod scope;
// Dedicated relay/notification worker. No routes or authenticated grants.
use sea_query::{PostgresQueryBuilder, SelectStatement};
use std::io::{self, Write};

fn install(
    out: &mut impl Write,
    name: &'static str,
    query: SelectStatement,
    grants: &'static str,
) -> io::Result<()> {
    let rows = query.to_string(PostgresQueryBuilder);
    let check = if grants == "select" {
        ""
    } else {
        " with local check option"
    };
    writeln!(
        out,
        "create or replace view private.relay_{name} with (security_barrier=true) as {rows}{check};
revoke all on private.relay_{name} from public,anon,authenticated,service_role;
grant {grants} on private.relay_{name} to service_role;"
    )
}

pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    crate::worker_login::validate_login(login)
        .map_err(|error| io::Error::new(error.kind(), "invalid mail worker login"))?;
    let preflight = crate::worker_login::mail(login);
    writeln!(
        out,
        "begin;
 set local search_path=pg_catalog;
 set local lock_timeout='5s';
 {preflight};"
    )?;
    let reads = [
        ("scope", scope::statement(login)),
        ("config", config::config()),
        ("admin", config::admin()),
        ("credentials", credentials::statement()),
    ];
    for (name, query) in reads {
        install(out, name, query, "select")?;
    }
    for (name, query, grants) in config_writes::statements()
        .into_iter()
        .chain(delivery_writes::statements())
    {
        install(out, name, query, grants)?;
    }
    writeln!(
        out,
        "comment on view private.relay_subscriptions is 'Luminovia Rust push relay v1 {login}';"
    )?;
    preparation::views(out)?;
    reminders::views(out)?;
    reminder_delivery::views(out, login)?;
    reminder_channels::views(out)?;
    reminder_outbox::views(out)?;
    super::delivery_events::install(out, login, true)?;
    super::activity_facts::worker_transitions::install(out, login, true)?;
    writeln!(out, "commit;")
}

#[test]
fn relay_credentials_and_delivery_keep_distinct_authorization() {
    use sea_query::PostgresQueryBuilder;
    let credentials = credentials::statement().to_string(PostgresQueryBuilder);
    let (smtp, imap) = credentials.split_once(" UNION ALL ").unwrap();
    assert!(smtp.contains(r#""private"."relay_admin""#));
    assert!(smtp.contains(r#""t"."protocol" = 'smtp'"#));
    assert!(imap.contains(r#""s"."internal""#));
    assert!(imap.contains(r#""t"."protocol" = 'imap'"#));
    assert!(!imap.contains("'transport'"));

    let writes = delivery_writes::statements();
    let subscriptions = writes[2].1.to_string(PostgresQueryBuilder);
    assert!(subscriptions.contains(
        r#""delivery"."subscription_generation" = "push_subscriptions"."consent_generation""#
    ));
    assert!(subscriptions.contains("'luminovia.relay_advance'"));
    let invalid = service_views(&mut Vec::new(), "service_role").unwrap_err();
    assert_eq!(invalid.to_string(), "invalid mail worker login");
}
