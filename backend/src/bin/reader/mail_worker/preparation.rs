use std::io::{self, Write};

#[path = "preparation/device.rs"]
mod device;
#[path = "preparation/heading.rs"]
mod heading;
#[path = "preparation/message.rs"]
mod message;
#[path = "preparation/recipient.rs"]
mod recipient;
#[path = "preparation/recipient_facts.rs"]
mod recipient_facts;

pub(super) fn views(out: &mut impl Write) -> io::Result<()> {
    for (name, query) in [
        ("message", message::statement()),
        ("recipient", recipient::statement()),
        ("device", device::statement()),
        ("heading", heading::statement()),
    ] {
        super::install(out, name, query, "select")?;
    }
    Ok(())
}

#[test]
fn preparation_keeps_legacy_placeholders_and_exact_message_scope() {
    use sea_query::PostgresQueryBuilder;
    let recipient = recipient::statement().to_string(PostgresQueryBuilder);
    for expected in [
        r#"FALSE AS "upcoming", FALSE AS "expiring""#,
        r#"FALSE AS "available""#,
        r#"AS "contract_end""#,
        r#"AS "contract_start_at""#,
        r#"AS "contract_expires_at""#,
        r#""n"."created_at" = "box"."occurrence_at""#,
        r#""scope"."internal""#,
    ] {
        assert!(recipient.contains(expected), "missing {expected}");
    }
    let message = message::statement().to_string(PostgresQueryBuilder);
    assert_eq!(message.matches(" UNION ALL ").count(), 1);
    assert!(message.contains(r#""e"."academy_authorized_at" IS NULL"#));
    let heading = heading::statement().to_string(PostgresQueryBuilder);
    assert_eq!(heading.matches(" UNION ALL ").count(), 3);
    assert!(heading.contains(r#"AS "job_id""#));
}
