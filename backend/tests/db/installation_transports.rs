//! Ported from `scripts/installation-transports-db-tests.mjs`.
//! Verify restrictive SQL policies with owned fixtures shaped like Storage
//! and private Realtime roles. Native HTTP/WebSocket delivery runs separately.

use crate::qa::{
    self, QaError,
    academy::{AcademyLimits, AcademyTerms, format_utc_millis, now_ms},
    db::{TestDatabaseOptions, q, with_test_database},
    util::{random_uuid, read_migration_text},
};

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

#[tokio::test]
async fn db_installation_transports() {
    if !qa::require_portal_test_mode("db_installation_transports") {
        return;
    }

    let transport_migration = read_migration_text("20261122007500_dormant_academy_transports.sql")
        .expect("transport migration must load");
    let meeting_migration = read_migration_text("20261122007600_course_meeting_link.sql")
        .expect("meeting migration must load");
    let course_access_migration = read_migration_text("20261122007700_academy_course_access.sql")
        .expect("course access migration must load");

    with_test_database(
        "installation_transport",
        TestDatabaseOptions::migrations_through("20261122007499"),
        move |db| async move {
            // The SQL runner intentionally has no Storage or Realtime service. Add only
            // the table shapes and permissive control policies needed to test composition.
            db.sql(
                "create schema storage; create schema realtime;\n    create table storage.buckets(id text primary key, public boolean not null);\n    create table storage.objects(id uuid primary key, bucket_id text not null references storage.buckets(id));\n    create table realtime.messages(id uuid primary key);\n    grant usage on schema storage, realtime to anon, authenticated, service_role;\n    grant select, insert, update on storage.buckets, storage.objects, realtime.messages to anon, authenticated, service_role;",
            )
            .await?;

            for name in ["storage.buckets", "storage.objects", "realtime.messages"] {
                db.sql(&format!(
                    "alter table {name} enable row level security;\n      create policy fictional_control on {name} for all to anon, authenticated using (true) with check (true);"
                ))
                .await?;
            }

            db.sql(transport_migration).await?;
            db.sql(meeting_migration).await?;
            db.sql(course_access_migration).await?;

            let marker_sample = random_uuid();
            db.sql(&format!(
                "insert into storage.buckets values ('fictional-private',false),('fictional-public',true);\n    insert into realtime.messages values ({});",
                q(&marker_sample)
            ))
            .await?;

            assert_eq!(
                db.sql("set role anon; select count(*) from storage.buckets")
                    .await?,
                "2"
            );
            assert_eq!(
                db.sql("set role authenticated; select count(*) from realtime.messages")
                    .await?,
                "1"
            );

            let id = random_uuid();
            let pin = format!(
                "select private.provision_customer_installation({},'customer-managed');",
                q(&id)
            );
            let err = db
                .sql(&pin)
                .await
                .expect_err("expected 55000 for public Storage bucket");
            assert!(
                err.matches("55000") && err.matches("private Storage buckets"),
                "{err}"
            );

            db.sql("delete from storage.buckets where id='fictional-public'")
                .await?;
            let object = random_uuid();
            db.sql(&format!(
                "insert into storage.objects values ({},'fictional-private')",
                q(&object)
            ))
            .await?;
            let err = db
                .sql(&pin)
                .await
                .expect_err("expected 55000 for non-empty Storage");
            assert!(
                err.matches("55000") && err.matches("empty Storage"),
                "{err}"
            );

            db.sql(&format!("delete from storage.objects where id={};", q(&object)))
                .await?;
            db.sql("alter table realtime.messages disable row level security")
                .await?;
            let err = db
                .sql(&pin)
                .await
                .expect_err("expected 55000 when realtime RLS disabled");
            assert!(
                err.matches("55000") && err.matches("every installed transport fence"),
                "{err}"
            );

            db.sql("alter table realtime.messages enable row level security")
                .await?;
            db.sql(&pin).await?;

            let now = now_ms();
            let release = "ab".repeat(20);
            let terms = AcademyTerms {
                installation_id: id.clone(),
                edition: "customer-managed".to_owned(),
                release_commit: release.clone(),
                issued_at: date_offset(now, -2.0)?,
                starts_at: date_offset(now, -1.0)?,
                expires_at: date_offset(now, 10.0)?,
                grace_until: date_offset(now, 12.0)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 25,
                    storage_bytes: 1_000_000,
                    api_requests_per_minute: 60,
                },
            };
            let terms_json = serde_json::to_string(&terms)?;
            db.sql(&format!(
                "select private.apply_verified_installation_licence({}::jsonb)",
                q(&terms_json)
            ))
            .await?;

            let enable_course_access = format!(
                "select private.configure_academy_course_access({},{},true)",
                q(&id),
                q(&release),
            );
            db.sql("alter table realtime.messages disable row level security")
                .await?;
            let err = db
                .sql(&enable_course_access)
                .await
                .expect_err("expected 55000 when transport fences disabled");
            assert!(
                err.matches("55000") && err.matches("transport fences"),
                "{err}"
            );

            db.sql("alter table realtime.messages enable row level security")
                .await?;
            db.sql(&enable_course_access).await?;

            // A trusted fixture can still present an object in a dedicated instance,
            // which ordinary runtime roles must neither enumerate nor mutate.
            let admin = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values ({},'admin@example.invalid');\n    insert into public.user_roles(user_id,role) values ({},'admin');\n    insert into storage.objects values ({},'fictional-private');",
                q(&admin),
                q(&admin),
                q(&object),
            ))
            .await?;

            assert_eq!(
                db.sql("set role anon; select count(*) from storage.objects")
                    .await?,
                "0"
            );
            assert_eq!(
                db.actor(&admin, "select count(*) from storage.buckets")
                    .await?,
                "0"
            );
            assert_eq!(
                db.actor(&admin, "select count(*) from realtime.messages")
                    .await?,
                "0"
            );

            let err = db
                .actor(
                    &admin,
                    "insert into realtime.messages values (gen_random_uuid())",
                )
                .await
                .expect_err("expected 42501 on realtime.messages insert");
            assert!(err.matches("42501"), "{err}");

            let err = db
                .actor(
                    &admin,
                    "insert into storage.objects values (gen_random_uuid(),'fictional-private')",
                )
                .await
                .expect_err("expected 42501 on storage.objects insert");
            assert!(err.matches("42501"), "{err}");

            let err = db
                .sql("set role service_role; insert into storage.buckets values ('blocked-public',true)")
                .await
                .expect_err("expected 42501 on public bucket insert");
            assert!(
                err.matches("42501") && err.matches("private Storage buckets"),
                "{err}"
            );

            let err = db
                .sql("set role service_role; update storage.buckets set public=true where id='fictional-private'")
                .await
                .expect_err("expected 42501 on public bucket update");
            assert!(
                err.matches("42501") && err.matches("private Storage buckets"),
                "{err}"
            );

            assert_eq!(
                db.sql(&format!(
                    "select count(*) from storage.objects where id={}",
                    q(&object)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(
                    "select count(*) from pg_policies where policyname='portal_internal_transport' and schemaname='public'",
                )
                .await?,
                db.sql(
                    "select count(*) from pg_class c join pg_namespace n on n.oid=c.relnamespace\n      where n.nspname='public' and c.relname in ('messages','message_reactions','chat_members','course_chat_activity')",
                )
                .await?,
            );

            println!(
                "PASS dedicated Storage provisioning, course access preflight and independent Storage and Realtime SQL fences"
            );
            Ok(())
        },
    )
    .await
    .expect("db_installation_transports failed");
}
