//! Ported from `scripts/delivery-data-boundaries-db-tests.mjs`.
//! Checks grants and index shape against the actual replayed PostgreSQL catalogue.

use crate::qa;
use crate::qa::db::with_default_test_database;

#[tokio::test]
async fn db_delivery_data_boundaries() {
    if !qa::require_portal_test_mode("db_delivery_data_boundaries") {
        return;
    }

    with_default_test_database("delivery_data_boundaries", |db| async move {
        db.sql("create extension if not exists plpgsql_check with schema extensions")
            .await?;
        let lint = db
            .sql(
                "select message from extensions.plpgsql_check_function_tb(
                   'private.deletion_scope_before_removal_appeals(text,uuid)'::regprocedure
                 ) where level in ('error', 'warning', 'warning extra', 'warning performance');",
            )
            .await?;
        assert_eq!(lint, "");

        let leaked_tables = db
            .sql(
                "select c.oid::regclass from pg_class c
                 where c.oid in ('private.assignment_removal_appeals'::regclass, 'private.chat_retention_default'::regclass)
                   and (not c.relrowsecurity
                     or has_table_privilege('authenticated', c.oid, 'SELECT,INSERT,UPDATE,DELETE')
                     or has_table_privilege('anon', c.oid, 'SELECT,INSERT,UPDATE,DELETE'));",
            )
            .await?;
        assert_eq!(leaked_tables, "");

        let exposed_definers = db
            .sql(
                "select p.oid::regprocedure from pg_proc p join pg_namespace n on n.oid=p.pronamespace
                 where p.proname in ('assignment_removal_appeals', 'submit_assignment_removal_appeal',
                   'review_assignment_removal_appeal', 'chat_retention_policy', 'set_chat_retention_policy',
                   'prune_chat_messages', 'ensure_chat_retention_schedule')
                   and ((n.nspname='public' and p.prosecdef)
                     or (n.nspname in ('public','private') and (has_function_privilege('anon',p.oid,'EXECUTE')
                       or not coalesce('search_path=\"\"'=any(p.proconfig),false)))
                     or (n.nspname='private' and p.proname='prune_chat_messages'
                       and has_function_privilege('authenticated',p.oid,'EXECUTE')));",
            )
            .await?;
        assert_eq!(exposed_definers, "");

        // Compare exact definitions on the new private relations. Indexes sharing a
        // prefix may address different query orderings or partial predicates.
        let duplicate_indexes = db
            .sql(
                "select string_agg(indexrelid::regclass::text, ', ' order by indexrelid::regclass::text)
                 from pg_index
                 where indrelid in ('private.assignment_removal_appeals'::regclass, 'private.chat_retention_default'::regclass)
                 group by indrelid, indclass, indcollation, indoption, indkey, indnkeyatts, indisunique,
                   pg_get_expr(indexprs,indrelid), pg_get_expr(indpred,indrelid)
                 having count(*) > 1;",
            )
            .await?;
        assert_eq!(duplicate_indexes, "");

        Ok(())
    })
    .await
    .expect("db_delivery_data_boundaries failed");
}
