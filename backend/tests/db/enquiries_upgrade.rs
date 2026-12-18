//! Ported from `scripts/enquiries-upgrade-db-tests.mjs`.
//! Replay accepted main first, then prove the unpublished enquiry addition
//! preserves the real owner-only notification function, ACL and fallback body.
//! Uses a UUID disposable database, never an ordinary or hosted schema.

use crate::qa;
use crate::qa::db::{TestDatabaseOptions, with_test_database};
use crate::qa::util::read_migration_text;

#[tokio::test]
async fn db_enquiries_upgrade() {
    if !qa::require_portal_test_mode("db_enquiries_upgrade") {
        return;
    }

    with_test_database(
        "enquiry_upgrade",
        TestDatabaseOptions::migrations_through("20261116121605"),
        |db| async move {
            let resolver_sql = "select jsonb_build_object('oid', oid, 'source', prosrc, 'acl', proacl, 'definer', prosecdef, 'config', proconfig)
                 from pg_proc
                 where oid = 'private.notification_target(text,uuid)'::regprocedure";
            let before = db.sql(resolver_sql).await?;
            db.sql(read_migration_text("20261116143242_website_enquiry_intake.sql")?)
                .await?;
            assert_eq!(
                db.sql(resolver_sql).await?,
                before,
                "Enquiry installation must preserve accepted resolver identity, body, ACL and configuration"
            );
            assert_eq!(
                db.sql("select to_regprocedure('private.enquiry_notification_target(text,uuid)') is not null")
                    .await?,
                "t"
            );
            assert_eq!(
                db.sql("select to_regprocedure('private.notification_target_before_enquiries(text,uuid)') is null")
                    .await?,
                "t"
            );
            for role in ["anon", "authenticated", "service_role"] {
                for name in ["notification_target", "enquiry_notification_target"] {
                    assert_eq!(
                        db.sql(&format!(
                            "select has_function_privilege('{role}','private.{name}(text,uuid)','EXECUTE')"
                        ))
                        .await?,
                        "f"
                    );
                }
            }
            println!(
                "PASS enquiry upgrade preserves accepted notification resolver OID/body/ACL/config and keeps both private helpers owner-only"
            );
            Ok(())
        },
    )
    .await
    .expect("db_enquiries_upgrade failed");
}
