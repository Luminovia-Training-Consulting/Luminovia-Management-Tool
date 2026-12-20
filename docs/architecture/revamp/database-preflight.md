# Database preflight for an installed portal

Run the SQL block in a dedicated PostgreSQL 17 session with complete visibility into the portal, auth and storage schemas. Save the block as a local file and use `psql -X -v ON_ERROR_STOP=1 -P pager=off -f preflight.sql` against the intended database. Repeat on the recovery copy before cutover. The transaction is read-only. The row security setting rejects filtered results and grants no additional privileges. On interruption roll back the same session.

Keep all 19 result sets in restricted operator storage. Any error makes the audit incomplete. Review the 48 counts in the last set individually. A reservation over ten minutes or an unconfirmed invitation over seven days is a review candidate. Approval, deletion and revocation require separate decisions. An email confirmation cannot prove an invitation link was clicked.

Check the statistics interval before investigating unused objects. A quiet table, a missing leading index, a sequential scan or zero recorded calls alone does not justify a schema change. Verify usage in external jobs and application code. For limited lists, `total_candidates` gives the full candidate count.

The Reader contract is expected to be incomplete before native installation. After installation run the stronger `luminovia-reader --check-cutover` check in [section 5.3](../../../deploy/hostinger/MIGRATION_RUST_ONLY.md). Verify physical storage bytes and checksums separately. Course source PDFs are linked through their digest in `building_block_sources`.

```sql
BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY;
SET LOCAL statement_timeout = '120s';
SET LOCAL lock_timeout = '3s';
SET LOCAL idle_in_transaction_session_timeout = '60s';
SET LOCAL row_security = off;
SET LOCAL search_path = pg_catalog;

SELECT 'observation' AS section, statement_timestamp() AS checked_at,
       current_setting('server_version_num') AS server_version,
       current_setting('transaction_read_only') AS read_only,
       current_setting('track_counts') AS track_counts,
       current_setting('track_functions') AS track_functions,
       pg_is_in_recovery() AS replica, stats_reset, numbackends,
       xact_commit, xact_rollback, deadlocks, temp_files, temp_bytes,
       blks_read, blks_hit, pg_database_size(datid) AS database_bytes
FROM pg_catalog.pg_stat_database
WHERE datname = current_database();

WITH expected(view_name, column_name, expected_type) AS (
  VALUES ('people_readiness','confirmed_after_invite','boolean'),
         ('course_room_creator','lms_enabled','boolean'),
         ('course_room_insert','job_id','uuid'),
         ('course_room_insert','owner_id','uuid')
)
SELECT 'reader_contract' AS section, e.*, c.relkind = 'v' AS is_view,
       format_type(a.atttypid, a.atttypmod) AS actual_type,
       coalesce(c.relkind = 'v' AND format_type(a.atttypid,a.atttypmod) = e.expected_type, false) AS matches
FROM expected e
LEFT JOIN pg_catalog.pg_namespace n ON n.nspname = 'private'
LEFT JOIN pg_catalog.pg_class c ON c.relnamespace = n.oid AND c.relname = e.view_name
LEFT JOIN pg_catalog.pg_attribute a ON a.attrelid = c.oid AND a.attname = e.column_name
  AND a.attnum > 0 AND NOT a.attisdropped
ORDER BY e.view_name, e.column_name;

SELECT 'schema_inventory' AS section, n.nspname AS schema_name, c.relkind,
       count(*) AS objects, sum(pg_relation_size(c.oid)) AS main_fork_bytes
FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
  AND c.relkind IN ('r','p','i','I','v','m','S','f')
GROUP BY n.nspname,c.relkind ORDER BY n.nspname,c.relkind;

SELECT 'largest_relations' AS section, count(*) OVER () AS total_candidates,
       t.schemaname, t.relname, pg_total_relation_size(t.relid) AS total_bytes,
       pg_table_size(t.relid) AS table_toast_bytes, pg_indexes_size(t.relid) AS index_bytes,
       t.n_live_tup, t.n_dead_tup, t.n_mod_since_analyze,
       greatest(t.last_analyze,t.last_autoanalyze) AS analyzed_at,
       greatest(t.last_vacuum,t.last_autovacuum) AS vacuumed_at
FROM pg_catalog.pg_stat_user_tables t JOIN pg_catalog.pg_class c ON c.oid = t.relid
WHERE c.relkind IN ('r','m')
ORDER BY total_bytes DESC,t.schemaname,t.relname LIMIT 60;

SELECT 'scan_activity' AS section, count(*) OVER () AS total_candidates,
       t.schemaname,t.relname,t.seq_scan,t.seq_tup_read,t.idx_scan,
       t.n_tup_ins,t.n_tup_upd,t.n_tup_del,t.n_tup_hot_upd,
       io.heap_blks_read,io.heap_blks_hit,io.idx_blks_read,io.idx_blks_hit
FROM pg_catalog.pg_stat_user_tables t
JOIN pg_catalog.pg_statio_user_tables io USING (relid)
WHERE t.seq_scan > 0 ORDER BY t.seq_tup_read DESC,t.schemaname,t.relname LIMIT 50;

SELECT 'invalid_indexes' AS section, s.schemaname,s.relname,s.indexrelname,
       i.indisvalid,i.indisready,i.indislive,i.indisunique,i.indisprimary
FROM pg_catalog.pg_index i JOIN pg_catalog.pg_stat_user_indexes s ON s.indexrelid=i.indexrelid
WHERE NOT (i.indisvalid AND i.indisready AND i.indislive)
ORDER BY s.schemaname,s.relname,s.indexrelname;

WITH indexes AS (
  SELECT s.schemaname,s.relname,s.indexrelname,i.indrelid,c.relam,
         i.indkey::text AS keys,i.indnkeyatts,i.indclass::text AS classes,
         i.indcollation::text AS collations,i.indoption::text AS options,
         i.indisunique,i.indnullsnotdistinct,i.indimmediate,
         pg_get_expr(i.indexprs,i.indrelid) AS expressions,
         pg_get_expr(i.indpred,i.indrelid) AS predicate,
         pg_relation_size(i.indexrelid) AS bytes,
         i.indisprimary OR i.indisreplident OR i.indisclustered OR i.indisexclusion
           OR EXISTS (SELECT 1 FROM pg_catalog.pg_constraint k WHERE k.conindid=i.indexrelid)
           AS special_use
  FROM pg_catalog.pg_index i
  JOIN pg_catalog.pg_class c ON c.oid=i.indexrelid
  JOIN pg_catalog.pg_stat_user_indexes s ON s.indexrelid=i.indexrelid
  WHERE i.indisvalid AND i.indisready AND i.indislive
)
SELECT 'matching_indexes' AS section,schemaname,relname,indisunique,
       array_agg(indexrelname ORDER BY indexrelname) AS indexes,
       bool_or(special_use) AS includes_special_use,sum(bytes) AS combined_bytes
FROM indexes
GROUP BY schemaname,relname,indrelid,relam,keys,indnkeyatts,classes,collations,
         options,indisunique,indnullsnotdistinct,indimmediate,expressions,predicate
HAVING count(*) > 1 ORDER BY combined_bytes DESC,schemaname,relname;

SELECT 'no_index_scans' AS section,count(*) OVER () AS total_candidates,
       s.schemaname,s.relname,s.indexrelname,pg_relation_size(s.indexrelid) AS bytes,
       t.n_tup_ins,t.n_tup_upd,t.n_tup_del
FROM pg_catalog.pg_stat_user_indexes s
JOIN pg_catalog.pg_index i USING (indexrelid)
JOIN pg_catalog.pg_stat_user_tables t ON t.relid=s.relid
WHERE s.idx_scan=0 AND i.indisvalid AND i.indisready AND i.indislive
  AND NOT (i.indisprimary OR i.indisunique OR i.indisexclusion OR i.indisreplident OR i.indisclustered)
  AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_constraint k WHERE k.conindid=i.indexrelid)
ORDER BY bytes DESC,s.schemaname,s.indexrelname LIMIT 60;

SELECT 'fk_without_full_btree_prefix' AS section,count(*) OVER () AS total_candidates,
       n.nspname AS schema_name,c.relname,k.conname,c.reltuples AS estimated_rows,
       ARRAY(SELECT a.attname FROM unnest(k.conkey) WITH ORDINALITY AS x(num,ord)
             JOIN pg_catalog.pg_attribute a ON a.attrelid=k.conrelid AND a.attnum=x.num
             ORDER BY x.ord) AS fk_columns
FROM pg_catalog.pg_constraint k JOIN pg_catalog.pg_class c ON c.oid=k.conrelid
JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
WHERE k.contype='f' AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
  AND NOT EXISTS (
    SELECT 1 FROM pg_catalog.pg_index i
    JOIN pg_catalog.pg_class ix ON ix.oid=i.indexrelid
    JOIN pg_catalog.pg_am am ON am.oid=ix.relam
    WHERE i.indrelid=k.conrelid AND i.indisvalid AND i.indisready AND i.indislive
      AND i.indpred IS NULL AND am.amname='btree' AND i.indnkeyatts>=cardinality(k.conkey)
      AND i.indkey[0:cardinality(k.conkey)-1] @> k.conkey
  )
ORDER BY estimated_rows DESC,n.nspname,c.relname,k.conname LIMIT 100;

SELECT 'unvalidated_constraints' AS section,n.nspname AS schema_name,
       c.relname,k.conname,k.contype
FROM pg_catalog.pg_constraint k JOIN pg_catalog.pg_namespace n ON n.oid=k.connamespace
LEFT JOIN pg_catalog.pg_class c ON c.oid=k.conrelid
WHERE NOT k.convalidated AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
ORDER BY n.nspname,c.relname,k.conname;

SELECT 'quiet_tables' AS section,count(*) OVER () AS total_candidates,
       t.schemaname,t.relname,t.n_live_tup,pg_total_relation_size(t.relid) AS bytes
FROM pg_catalog.pg_stat_user_tables t JOIN pg_catalog.pg_class c ON c.oid=t.relid
WHERE c.relkind IN ('r','m') AND t.seq_scan=0 AND coalesce(t.idx_scan,0)=0
  AND t.n_tup_ins=0 AND t.n_tup_upd=0 AND t.n_tup_del=0
ORDER BY bytes DESC,t.schemaname,t.relname LIMIT 50;

SELECT 'views_without_catalog_consumers' AS section,count(*) OVER () AS total_candidates,
       n.nspname AS schema_name,c.relname,c.relkind,c.relispopulated
FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
WHERE c.relkind IN ('v','m') AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
  AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend d
    WHERE d.refclassid='pg_class'::regclass AND d.refobjid=c.oid AND d.deptype='n'
      AND NOT (d.classid='pg_rewrite'::regclass AND EXISTS (
        SELECT 1 FROM pg_catalog.pg_rewrite r WHERE r.oid=d.objid AND r.ev_class=c.oid)))
ORDER BY n.nspname,c.relname LIMIT 80;

SELECT 'trigger_activity' AS section,count(*) OVER () AS total_candidates,
       n.nspname AS schema_name,c.relname,t.tgname,t.tgenabled,p.proname,
       s.calls AS function_calls,s.total_time AS function_ms
FROM pg_catalog.pg_trigger t JOIN pg_catalog.pg_class c ON c.oid=t.tgrelid
JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
JOIN pg_catalog.pg_proc p ON p.oid=t.tgfoid
LEFT JOIN pg_catalog.pg_stat_user_functions s ON s.funcid=t.tgfoid
WHERE NOT t.tgisinternal AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
ORDER BY (t.tgenabled='D') DESC,s.total_time DESC NULLS LAST,n.nspname,c.relname,t.tgname LIMIT 80;

SELECT 'routine_activity' AS section,n.nspname AS schema_name,p.prokind,
       count(*) AS routines,count(*) FILTER (WHERE p.prosecdef) AS security_definer,
       count(*) FILTER (WHERE s.calls IS NULL) AS untracked,
       count(*) FILTER (WHERE s.calls=0) AS zero_calls,sum(s.calls) AS calls,sum(s.total_time) AS total_ms
FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace
LEFT JOIN pg_catalog.pg_stat_user_functions s ON s.funcid=p.oid
WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' AND p.prokind IN ('f','p')
GROUP BY n.nspname,p.prokind ORDER BY n.nspname,p.prokind;

SELECT 'tracked_routines' AS section,count(*) OVER () AS total_candidates,
       schemaname,funcname,funcid,calls,total_time,self_time
FROM pg_catalog.pg_stat_user_functions
ORDER BY total_time DESC NULLS LAST,schemaname,funcname,funcid LIMIT 50;

SELECT 'roles' AS section,rolcanlogin,rolinherit,rolsuper,rolbypassrls,
       rolcreaterole,rolcreatedb,rolreplication,count(*) AS roles
FROM pg_catalog.pg_roles WHERE rolname !~ '^pg_'
GROUP BY rolcanlogin,rolinherit,rolsuper,rolbypassrls,rolcreaterole,rolcreatedb,rolreplication
ORDER BY rolcanlogin,rolsuper,rolbypassrls;

WITH grants AS (
  SELECT c.relnamespace,c.relowner,c.oid,'relation' AS scope,c.relacl AS acl
  FROM pg_catalog.pg_class c WHERE c.relkind IN ('r','p','v','m','f') AND c.relacl IS NOT NULL
  UNION ALL
  SELECT c.relnamespace,c.relowner,c.oid,'column',a.attacl
  FROM pg_catalog.pg_class c JOIN pg_catalog.pg_attribute a ON a.attrelid=c.oid
  WHERE a.attnum>0 AND NOT a.attisdropped AND a.attacl IS NOT NULL
)
SELECT 'grants' AS section,n.nspname AS schema_name,g.scope,
       CASE WHEN x.grantee=0 THEN 'PUBLIC'
            WHEN r.rolname IN ('anon','authenticated','service_role') THEN r.rolname::text
            ELSE 'other' END AS recipient,
       x.privilege_type,count(DISTINCT g.oid) AS objects,count(*) AS grants
FROM grants g JOIN pg_catalog.pg_namespace n ON n.oid=g.relnamespace
CROSS JOIN LATERAL aclexplode(g.acl) x LEFT JOIN pg_catalog.pg_roles r ON r.oid=x.grantee
WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' AND x.grantee<>g.relowner
GROUP BY n.nspname,g.scope,recipient,x.privilege_type ORDER BY 2,3,4,5;

SELECT 'row_security' AS section,n.nspname AS schema_name,c.relrowsecurity AS enabled,
       c.relforcerowsecurity AS forced,count(*) AS tables,
       count(*) FILTER (WHERE NOT EXISTS (
         SELECT 1 FROM pg_catalog.pg_policy p WHERE p.polrelid=c.oid)) AS without_policy
FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
WHERE c.relkind IN ('r','p') AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
GROUP BY n.nspname,c.relrowsecurity,c.relforcerowsecurity ORDER BY 2,3,4;

SELECT 'duplicates.public_user_id_groups' AS check_name, count(*) AS affected_count
FROM (
    SELECT 1 FROM public.profiles
    GROUP BY luminovia_user_id HAVING count(*) > 1
) AS duplicate_groups
UNION ALL
SELECT 'duplicates.role_groups' AS check_name, count(*) AS affected_count
FROM (
    SELECT 1 FROM public.user_roles
    GROUP BY user_id, role HAVING count(*) > 1
) AS duplicate_groups
UNION ALL
SELECT 'review.active_company_name_country_groups' AS check_name, count(*) AS affected_count
FROM (
    SELECT 1 FROM public.organisations
    WHERE archived_at IS NULL
    GROUP BY lower(btrim(name)), lower(btrim(coalesce(country, ''))) HAVING count(*) > 1
) AS duplicate_groups
UNION ALL
SELECT 'review.active_contact_email_groups' AS check_name, count(*) AS affected_count
FROM (
    SELECT 1 FROM public.organisation_contacts
    WHERE archived_at IS NULL AND btrim(email) <> ''
    GROUP BY organisation_id, lower(btrim(email)) HAVING count(*) > 1
) AS duplicate_groups
UNION ALL
SELECT 'review.same_course_time_groups' AS check_name, count(*) AS affected_count
FROM (
    SELECT 1 FROM public.course_sessions
    GROUP BY course_run_id, starts_at, ends_at HAVING count(*) > 1
) AS duplicate_groups
UNION ALL
SELECT 'duplicates.enrolment_groups' AS check_name, count(*) AS affected_count
FROM (
    SELECT 1 FROM public.course_enrolments
    GROUP BY course_run_id, user_id HAVING count(*) > 1
) AS duplicate_groups
UNION ALL
SELECT 'duplicates.training_import_groups' AS check_name, count(*) AS affected_count
FROM (
    SELECT 1 FROM private.training_block_imports
    GROUP BY organisation_id, source_key, external_id HAVING count(*) > 1
) AS duplicate_groups
UNION ALL
SELECT 'duplicates.version_number_groups' AS check_name, count(*) AS affected_count
FROM (
    SELECT 1 FROM public.document_versions
    GROUP BY document_id, version HAVING count(*) > 1
) AS duplicate_groups
UNION ALL
SELECT 'duplicates.object_path_groups' AS check_name, count(*) AS affected_count
FROM (
    SELECT 1 FROM public.document_versions
    GROUP BY object_path HAVING count(*) > 1
) AS duplicate_groups
UNION ALL
SELECT 'duplicates.storage_object_groups' AS check_name, count(*) AS affected_count
FROM (
    SELECT 1 FROM storage.objects
    WHERE bucket_id IN ('portal-clean', 'portal-quarantine')
    GROUP BY bucket_id, name HAVING count(*) > 1
) AS duplicate_groups
UNION ALL
SELECT 'orphan.auth_without_profile' AS check_name, count(*) AS affected_count
FROM auth.users AS src
WHERE src.id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.profiles AS dst WHERE dst.id = src.id)
UNION ALL
SELECT 'orphan.profile_without_auth' AS check_name, count(*) AS affected_count
FROM public.profiles AS src
WHERE src.id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM auth.users AS dst WHERE dst.id = src.id)
UNION ALL
SELECT 'orphan.role_without_profile' AS check_name, count(*) AS affected_count
FROM public.user_roles AS src
WHERE src.user_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.profiles AS dst WHERE dst.id = src.user_id)
UNION ALL
SELECT 'orphan.password_setup_without_auth' AS check_name, count(*) AS affected_count
FROM private.account_password_setup AS src
WHERE src.user_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM auth.users AS dst WHERE dst.id = src.user_id)
UNION ALL
SELECT 'orphan.invite_without_profile' AS check_name, count(*) AS affected_count
FROM public.invitation_requests AS src
WHERE src.auth_user_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.profiles AS dst WHERE dst.id = src.auth_user_id)
UNION ALL
SELECT 'orphan.contact_without_company' AS check_name, count(*) AS affected_count
FROM public.organisation_contacts AS src
WHERE src.organisation_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.organisations AS dst WHERE dst.id = src.organisation_id)
UNION ALL
SELECT 'orphan.run_without_template' AS check_name, count(*) AS affected_count
FROM public.course_runs AS src
WHERE src.template_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.course_templates AS dst WHERE dst.id = src.template_id)
UNION ALL
SELECT 'orphan.run_without_company' AS check_name, count(*) AS affected_count
FROM public.course_runs AS src
WHERE src.organisation_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.organisations AS dst WHERE dst.id = src.organisation_id)
UNION ALL
SELECT 'orphan.session_without_run' AS check_name, count(*) AS affected_count
FROM public.course_sessions AS src
WHERE src.course_run_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.course_runs AS dst WHERE dst.id = src.course_run_id)
UNION ALL
SELECT 'orphan.enrolment_without_run' AS check_name, count(*) AS affected_count
FROM public.course_enrolments AS src
WHERE src.course_run_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.course_runs AS dst WHERE dst.id = src.course_run_id)
UNION ALL
SELECT 'orphan.enrolment_without_profile' AS check_name, count(*) AS affected_count
FROM public.course_enrolments AS src
WHERE src.user_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.profiles AS dst WHERE dst.id = src.user_id)
UNION ALL
SELECT 'orphan.job_without_run' AS check_name, count(*) AS affected_count
FROM public.jobs AS src
WHERE src.course_run_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.course_runs AS dst WHERE dst.id = src.course_run_id)
UNION ALL
SELECT 'orphan.job_session_without_job' AS check_name, count(*) AS affected_count
FROM public.job_sessions AS src
WHERE src.job_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.jobs AS dst WHERE dst.id = src.job_id)
UNION ALL
SELECT 'orphan.job_session_without_course_session' AS check_name, count(*) AS affected_count
FROM public.job_sessions AS src
WHERE src.course_session_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.course_sessions AS dst WHERE dst.id = src.course_session_id)
UNION ALL
SELECT 'orphan.claim_without_job' AS check_name, count(*) AS affected_count
FROM public.job_claims AS src
WHERE src.job_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.jobs AS dst WHERE dst.id = src.job_id)
UNION ALL
SELECT 'orphan.claim_without_lecturer' AS check_name, count(*) AS affected_count
FROM public.job_claims AS src
WHERE src.lecturer_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.profiles AS dst WHERE dst.id = src.lecturer_id)
UNION ALL
SELECT 'orphan.assignment_without_claim' AS check_name, count(*) AS affected_count
FROM public.assignment_sessions AS src
WHERE src.claim_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.job_claims AS dst WHERE dst.id = src.claim_id)
UNION ALL
SELECT 'orphan.document_without_owner' AS check_name, count(*) AS affected_count
FROM public.documents AS src
WHERE src.owner_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.profiles AS dst WHERE dst.id = src.owner_id)
UNION ALL
SELECT 'orphan.version_without_document' AS check_name, count(*) AS affected_count
FROM public.document_versions AS src
WHERE src.document_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.documents AS dst WHERE dst.id = src.document_id)
UNION ALL
SELECT 'orphan.version_without_uploader' AS check_name, count(*) AS affected_count
FROM public.document_versions AS src
WHERE src.uploaded_by IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.profiles AS dst WHERE dst.id = src.uploaded_by)
UNION ALL
SELECT 'orphan.training_link_without_import' AS check_name, count(*) AS affected_count
FROM private.training_block_document_links AS src
WHERE src.job_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM private.training_block_imports AS dst WHERE dst.job_id = src.job_id)
UNION ALL
SELECT 'orphan.source_without_block' AS check_name, count(*) AS affected_count
FROM public.building_block_sources AS src
WHERE src.building_block_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM public.building_blocks AS dst WHERE dst.id = src.building_block_id)
UNION ALL
SELECT 'review.active_profile_without_role' AS check_name, count(*) AS affected_count
FROM public.profiles p
WHERE p.active AND NOT EXISTS (SELECT 1 FROM public.user_roles r WHERE r.user_id = p.id)
UNION ALL
SELECT 'review.active_profile_unconfirmed' AS check_name, count(*) AS affected_count
FROM public.profiles p JOIN auth.users u ON u.id = p.id
WHERE p.active AND u.email_confirmed_at IS NULL
UNION ALL
SELECT 'review.active_password_setup_pending' AS check_name, count(*) AS affected_count
FROM private.account_password_setup s JOIN public.profiles p ON p.id = s.user_id
WHERE p.active
UNION ALL
SELECT 'review.invite_reserved_over_10m' AS check_name, count(*) AS affected_count
FROM public.invitation_requests
WHERE status = 'reserved' AND created_at < transaction_timestamp() - interval '10 minutes'
UNION ALL
SELECT 'review.account_creation_reserved_over_10m' AS check_name, count(*) AS affected_count
FROM private.account_creation_requests
WHERE status = 'reserved' AND created_at < transaction_timestamp() - interval '10 minutes'
UNION ALL
SELECT 'invalid.sent_invite_missing_target_or_completion' AS check_name, count(*) AS affected_count
FROM public.invitation_requests
WHERE status = 'sent' AND (auth_user_id IS NULL OR completed_at IS NULL)
UNION ALL
SELECT 'review.sent_invite_unconfirmed_over_7d' AS check_name, count(*) AS affected_count
FROM public.invitation_requests i JOIN auth.users u ON u.id = i.auth_user_id
WHERE i.status = 'sent' AND i.completed_at < transaction_timestamp() - interval '7 days'
  AND u.email_confirmed_at IS NULL
UNION ALL
SELECT 'invalid.job_session_course_mismatch' AS check_name, count(*) AS affected_count
FROM public.job_sessions s JOIN public.jobs j ON j.id = s.job_id
JOIN public.course_sessions c ON c.id = s.course_session_id
WHERE j.course_run_id IS DISTINCT FROM c.course_run_id
UNION ALL
SELECT 'invalid.claim_contract_lecturer_mismatch' AS check_name, count(*) AS affected_count
FROM public.job_claims c LEFT JOIN public.contracts t ON t.id = c.contract_id
WHERE c.contract_id IS NOT NULL AND t.user_id IS DISTINCT FROM c.lecturer_id
UNION ALL
SELECT 'invalid.training_import_target' AS check_name, count(*) AS affected_count
FROM private.training_block_imports i
LEFT JOIN public.jobs j ON j.id = i.job_id
LEFT JOIN public.course_runs c ON c.id = i.course_run_id
LEFT JOIN public.organisations o ON o.id = i.organisation_id
WHERE j.course_run_id IS DISTINCT FROM i.course_run_id
   OR c.organisation_id IS DISTINCT FROM i.organisation_id OR o.id IS NULL
UNION ALL
SELECT 'invalid.training_document_reference' AS check_name, count(*) AS affected_count
FROM private.training_block_document_links l
LEFT JOIN public.document_versions v ON v.id = l.document_version_id
WHERE v.sha256 IS DISTINCT FROM l.sha256
UNION ALL
SELECT 'invalid.current_version_reference' AS check_name, count(*) AS affected_count
FROM public.documents d
WHERE d.current_version_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM public.document_versions v
    WHERE v.id = d.current_version_id AND v.document_id = d.id
)
UNION ALL
SELECT 'invalid.live_clean_document_without_clean_current_version' AS check_name, count(*) AS affected_count
FROM public.documents d
WHERE d.deleted_at IS NULL AND d.status = 'clean' AND NOT EXISTS (
    SELECT 1 FROM public.document_versions v
    WHERE v.id = d.current_version_id AND v.document_id = d.id AND v.status = 'clean'
)
UNION ALL
SELECT 'review.live_clean_version_without_storage_metadata' AS check_name, count(*) AS affected_count
FROM public.document_versions v JOIN public.documents d ON d.id = v.document_id
WHERE d.deleted_at IS NULL AND v.status = 'clean'
  AND NOT EXISTS (SELECT 1 FROM storage.objects o
                  WHERE o.bucket_id = 'portal-clean' AND o.name = v.object_path)
UNION ALL
SELECT 'review.unreferenced_storage_metadata' AS check_name, count(*) AS affected_count
FROM storage.objects o
WHERE o.bucket_id IN ('portal-clean', 'portal-quarantine')
  AND NOT EXISTS (SELECT 1 FROM public.document_versions v WHERE v.object_path = o.name)
  AND NOT EXISTS (SELECT 1 FROM public.building_block_sources s
                  WHERE o.bucket_id = 'portal-clean' AND o.name = 'course-sources/' || s.sha256 || '.pdf')
UNION ALL
SELECT 'review.primary_source_without_storage_metadata' AS check_name, count(*) AS affected_count
FROM public.building_block_sources s
WHERE s.is_primary AND NOT EXISTS (
    SELECT 1 FROM storage.objects o
    WHERE o.bucket_id = 'portal-clean' AND o.name = 'course-sources/' || s.sha256 || '.pdf'
)
ORDER BY check_name;

ROLLBACK;
```
