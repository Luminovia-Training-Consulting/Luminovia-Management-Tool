//! Only a publication authenticated by the current command can publish an
//! offer. Install after the publication boundary and the native recipient
//! policy. Do not expose addresses, learner profiles or subscription data.
use super::commands::Commands;
use std::io::{self, Write};

#[path = "offer_mail/delivery.rs"]
mod delivery;
#[path = "offer_mail/source.rs"]
mod source;

fn job() -> sea_query::Expr {
    super::commands::setting_uuid("luminovia.published_job")
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let mut c = Commands::new(out, Some(login));
    source::install(&mut c)?;
    delivery::install(&mut c)
}

#[test]
fn offer_mail_retains_recipient_scope_and_insert_columns() {
    let mut output = Vec::new();
    install(&mut output, "offer_mail_test").unwrap();
    let sql = String::from_utf8(output).unwrap();
    for gate in [
        "course_offer_mail_publications",
        "pg_locks",
        "ExclusiveLock",
        "luminovia.filter_resource",
        "luminovia.offer_mail_ids",
        "np_selected",
        "email_confirmed_at",
    ] {
        assert!(sql.contains(gate), "missing offer-mail gate {gate}");
    }
    assert_eq!(sql.matches("from public.notifications n").count(), 2);
    assert!(sql.contains(r#""n"."resource_id" = "#));
    assert!(sql.contains("pg_catalog.string_to_array"));
    assert!(sql.contains("insert(user_id,kind,resource_id) on private.offer_mail_notices"));
    assert!(sql.contains("insert(notification_id,occurrence_at) on private.offer_mail_outbox"));
    assert!(
        sql.contains("select user_id,email_enabled,version from private.delivery_preferences d")
    );
}
