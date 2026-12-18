//! Ported from `scripts/sales-pipeline-retirement-db-tests.mjs`.
//! Checks sales pipeline retirement against fictional records written with the
//! previous application API.

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{random_uuid, read_migration_text};

const RETIREMENT: &str = "20261126232000_retire_sales_pipeline.sql";

async fn snapshot(db: &TestDatabase, schema: &str, opportunity: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "
        select jsonb_build_object(
          'record', (select to_jsonb(o) from {schema}.crm_opportunities o where id = {opp}),
          'events', (select jsonb_agg(to_jsonb(e) order by version) from {schema}.crm_opportunity_events e where opportunity_id = {opp})
        )
      ",
        opp = q(opportunity),
    ))
    .await
}

#[tokio::test]
async fn db_sales_pipeline_retirement() {
    if !require_portal_test_mode("db_sales_pipeline_retirement") {
        return;
    }

    with_test_database(
        "sales_pipeline_retirement",
        TestDatabaseOptions::migrations_through("20261126223000"),
        |db| async move {
            let manager = random_uuid();
            let company = random_uuid();
            let manager_email = format!("{manager}@example.invalid");

            db.sql(&format!(
                "
      insert into auth.users (id, email, email_confirmed_at)
      values ({mgr}, {email}, now());
      insert into public.user_roles (user_id, role) values ({mgr}, 'management');
      insert into public.organisations (id, name) values ({comp}, 'Fictional company');
    ",
                mgr = q(&manager),
                email = q(&manager_email),
                comp = q(&company),
            ))
            .await?;

            let opportunity = db
                .actor(
                    &manager,
                    &format!(
                        "select public.create_crm_opportunity({}, 'Fictional enquiry', 2500, 'EUR', {})",
                        q(&company),
                        q(&random_uuid()),
                    ),
                )
                .await?;

            db.actor(
                &manager,
                &format!(
                    "select public.update_crm_opportunity_forecast({}, {}, 42.5, '2026-12-31', 1, {})",
                    q(&company),
                    q(&opportunity),
                    q(&random_uuid()),
                ),
            )
            .await?;

            let before = snapshot(&db, "public", &opportunity).await?;
            assert_eq!(before["record"]["close_probability"], json!(42.5));
            let event_types: Vec<&str> = before["events"]
                .as_array()
                .ok_or_else(|| QaError::new("expected events array"))?
                .iter()
                .map(|entry| {
                    entry["event_type"]
                        .as_str()
                        .ok_or_else(|| QaError::new("expected event_type string"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            assert_eq!(event_types, vec!["created", "forecast_updated"]);

            db.sql(read_migration_text(RETIREMENT)?).await?;
            assert_eq!(snapshot(&db, "private", &opportunity).await?, before);

            assert_eq!(
                db.sql(
                    "
        select to_regclass('public.crm_opportunities') is null
           and to_regclass('public.crm_opportunity_events') is null
           and not exists (
             select from pg_proc p join pg_namespace n on n.oid = p.pronamespace
             where n.nspname in ('public', 'private') and p.proname in (
               'create_crm_opportunity', 'list_crm_opportunities', 'list_crm_opportunity_page',
               'list_crm_opportunity_events', 'move_crm_opportunity', 'update_crm_opportunity_forecast'
             )
           )
      ",
                )
                .await?,
                "t"
            );

            assert_eq!(
                db.sql(
                    "
        select bool_and(not has_table_privilege(role_name, relation, 'SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER'))
        from unnest(array['anon', 'authenticated', 'service_role']) as roles(role_name)
        cross join unnest(array['private.crm_opportunities', 'private.crm_opportunity_events']) as tables(relation)
      ",
                )
                .await?,
                "t"
            );

            let err = db
                .sql(&format!(
                    "update private.crm_opportunity_events set to_stage = 'lost' where opportunity_id = {}",
                    q(&opportunity),
                ))
                .await
                .expect_err("expected 42501 crm_opportunity_history_immutable");
            assert!(
                err.message
                    .find("42501")
                    .is_some_and(|idx| err.message[idx..].contains("crm_opportunity_history_immutable")),
                "expected 42501.*crm_opportunity_history_immutable, got: {err}"
            );

            db.sql(&format!(
                "delete from public.organisations where id = {}; delete from auth.users where id = {};",
                q(&company),
                q(&manager),
            ))
            .await?;
            assert_eq!(snapshot(&db, "private", &opportunity).await?, before);

            println!(
                "Sales pipeline retirement preserved archived rows and removed application access and deletion blockers."
            );
            Ok(())
        },
    )
    .await
    .expect("db_sales_pipeline_retirement failed");
}
