-- Export catalogue metadata from the project-owned disposable replay.
-- Run with the replay connection selected:
-- psql -X -qAt -f scripts/revamp/catalogue.sql
-- Stdout contains one JSON document. The query reads catalogue metadata only.
\set ON_ERROR_STOP 1
\set QUIET 1
\pset format unaligned
\pset tuples_only on

BEGIN TRANSACTION READ ONLY;
SET LOCAL search_path TO pg_catalog;
SET LOCAL TimeZone TO 'UTC';
SET LOCAL DateStyle TO 'ISO, YMD';
SET LOCAL IntervalStyle TO 'postgres';
SET LOCAL quote_all_identifiers TO off;

WITH
app_schemas AS (
    SELECT oid, nspname::text AS name, nspowner, nspacl
    FROM pg_catalog.pg_namespace
    WHERE nspname IN ('public', 'private')
),
-- These managed relations provide context for project integration points.
boundary(schema_name, relation_name) AS (
    VALUES ('auth', 'users'), ('auth', 'audit_log_entries'),
           ('storage', 'objects'), ('storage', 'buckets')
),
relations AS (
    SELECT c.*, n.nspname::text AS schema_name, c.relname::text AS name,
           a.oid IS NOT NULL AS in_app_schema
    FROM pg_catalog.pg_class c
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
    LEFT JOIN app_schemas a ON a.oid = n.oid
    WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
      AND (a.oid IS NOT NULL OR EXISTS (
          SELECT 1
          FROM boundary b
          WHERE b.schema_name = n.nspname::text
            AND b.relation_name = c.relname::text
      ))
),
routines AS (
    SELECT p.*, n.name AS schema_name, p.proname::text AS name,
           pg_catalog.pg_get_function_identity_arguments(p.oid) AS identity_args
    FROM pg_catalog.pg_proc p
    JOIN app_schemas n ON n.oid = p.pronamespace
),
-- Extension membership and current ownership are separate catalogue facts.
extension_members AS (
    SELECT d.classid, d.objid, e.extname::text AS extension
    FROM pg_catalog.pg_depend d
    JOIN pg_catalog.pg_extension e ON e.oid = d.refobjid
    WHERE d.refclassid = 'pg_catalog.pg_extension'::regclass
      AND d.deptype = 'e'
      AND d.objsubid = 0
),
-- Aggregate implementation details are not function definitions: PostgreSQL
-- does not return CREATE FUNCTION text for aggregate pg_proc entries.
aggregates AS (
    SELECT p.oid,
           a.aggkind,
           a.aggnumdirectargs,
           pg_catalog.format_type(a.aggtranstype, NULL) AS transition_type,
           a.aggtransspace AS transition_space,
           CASE WHEN trans.oid IS NULL THEN NULL
                ELSE pg_catalog.format('%I.%I(%s)', trans_ns.nspname,
                     trans.proname,
                     pg_catalog.pg_get_function_identity_arguments(trans.oid))
           END AS transition_function,
           CASE WHEN final.oid IS NULL THEN NULL
                ELSE pg_catalog.format('%I.%I(%s)', final_ns.nspname,
                     final.proname,
                     pg_catalog.pg_get_function_identity_arguments(final.oid))
           END AS final_function,
           CASE WHEN combine.oid IS NULL THEN NULL
                ELSE pg_catalog.format('%I.%I(%s)', combine_ns.nspname,
                     combine.proname,
                     pg_catalog.pg_get_function_identity_arguments(combine.oid))
           END AS combine_function,
           CASE WHEN serial.oid IS NULL THEN NULL
                ELSE pg_catalog.format('%I.%I(%s)', serial_ns.nspname,
                     serial.proname,
                     pg_catalog.pg_get_function_identity_arguments(serial.oid))
           END AS serial_function,
           CASE WHEN deserial.oid IS NULL THEN NULL
                ELSE pg_catalog.format('%I.%I(%s)', deserial_ns.nspname,
                     deserial.proname,
                     pg_catalog.pg_get_function_identity_arguments(deserial.oid))
           END AS deserial_function,
           pg_catalog.format_type(a.aggmtranstype, NULL) AS moving_transition_type,
           a.aggmtransspace AS moving_transition_space,
           CASE WHEN mtrans.oid IS NULL THEN NULL
                ELSE pg_catalog.format('%I.%I(%s)', mtrans_ns.nspname,
                     mtrans.proname,
                     pg_catalog.pg_get_function_identity_arguments(mtrans.oid))
           END AS moving_transition_function,
           CASE WHEN minv.oid IS NULL THEN NULL
                ELSE pg_catalog.format('%I.%I(%s)', minv_ns.nspname,
                     minv.proname,
                     pg_catalog.pg_get_function_identity_arguments(minv.oid))
           END AS moving_inverse_function,
           CASE WHEN mfinal.oid IS NULL THEN NULL
                ELSE pg_catalog.format('%I.%I(%s)', mfinal_ns.nspname,
                     mfinal.proname,
                     pg_catalog.pg_get_function_identity_arguments(mfinal.oid))
           END AS moving_final_function,
           CASE WHEN a.aggsortop = 0 THEN NULL
                ELSE pg_catalog.jsonb_build_object(
                    'schema', sort_ns.nspname,
                    'name', sort_op.oprname,
                    'left_type', CASE WHEN sort_op.oprleft = 0 THEN NULL
                                      ELSE pg_catalog.format_type(sort_op.oprleft, NULL)
                                 END,
                    'right_type', CASE WHEN sort_op.oprright = 0 THEN NULL
                                       ELSE pg_catalog.format_type(sort_op.oprright, NULL)
                                  END
                )
           END AS sort_operator,
           a.aggfinalmodify AS final_modify,
           a.aggmfinalmodify AS moving_final_modify,
           a.aggfinalextra AS final_extra,
           a.aggmfinalextra AS moving_final_extra,
           a.agginitval AS initial_condition,
           a.aggminitval AS moving_initial_condition
    FROM routines p
    JOIN pg_catalog.pg_aggregate a ON a.aggfnoid = p.oid
    LEFT JOIN pg_catalog.pg_proc trans ON trans.oid = a.aggtransfn
    LEFT JOIN pg_catalog.pg_namespace trans_ns ON trans_ns.oid = trans.pronamespace
    LEFT JOIN pg_catalog.pg_proc final ON final.oid = a.aggfinalfn
    LEFT JOIN pg_catalog.pg_namespace final_ns ON final_ns.oid = final.pronamespace
    LEFT JOIN pg_catalog.pg_proc combine ON combine.oid = a.aggcombinefn
    LEFT JOIN pg_catalog.pg_namespace combine_ns ON combine_ns.oid = combine.pronamespace
    LEFT JOIN pg_catalog.pg_proc serial ON serial.oid = a.aggserialfn
    LEFT JOIN pg_catalog.pg_namespace serial_ns ON serial_ns.oid = serial.pronamespace
    LEFT JOIN pg_catalog.pg_proc deserial ON deserial.oid = a.aggdeserialfn
    LEFT JOIN pg_catalog.pg_namespace deserial_ns ON deserial_ns.oid = deserial.pronamespace
    LEFT JOIN pg_catalog.pg_proc mtrans ON mtrans.oid = a.aggmtransfn
    LEFT JOIN pg_catalog.pg_namespace mtrans_ns ON mtrans_ns.oid = mtrans.pronamespace
    LEFT JOIN pg_catalog.pg_proc minv ON minv.oid = a.aggminvtransfn
    LEFT JOIN pg_catalog.pg_namespace minv_ns ON minv_ns.oid = minv.pronamespace
    LEFT JOIN pg_catalog.pg_proc mfinal ON mfinal.oid = a.aggmfinalfn
    LEFT JOIN pg_catalog.pg_namespace mfinal_ns ON mfinal_ns.oid = mfinal.pronamespace
    LEFT JOIN pg_catalog.pg_operator sort_op ON sort_op.oid = a.aggsortop
    LEFT JOIN pg_catalog.pg_namespace sort_ns ON sort_ns.oid = sort_op.oprnamespace
),
-- Null ACLs use PostgreSQL's built-in defaults; empty ACLs remain empty.
-- Default ACL records describe separately configured future-object grants.
acl_sources(kind, schema_name, name, detail, acl, fallback) AS (
    SELECT 'schema', name, name, '', nspacl,
           pg_catalog.acldefault('n', nspowner)
    FROM app_schemas
    UNION ALL
    SELECT 'relation', schema_name, name, '', relacl,
           pg_catalog.acldefault(
               (CASE WHEN relkind = 'S' THEN 's' ELSE 'r' END)::"char",
               relowner
           )
    FROM relations
    UNION ALL
    SELECT 'routine', schema_name, name, identity_args, proacl,
           pg_catalog.acldefault('f', proowner)
    FROM routines
    UNION ALL
    SELECT 'column', r.schema_name, r.name, a.attname::text, a.attacl,
           '{}'::pg_catalog.aclitem[]
    FROM relations r
    JOIN pg_catalog.pg_attribute a
      ON a.attrelid = r.oid AND a.attnum > 0 AND NOT a.attisdropped
    WHERE a.attacl IS NOT NULL
    UNION ALL
    SELECT 'future_default', COALESCE(n.name, ''),
           pg_catalog.pg_get_userbyid(d.defaclrole)::text,
           d.defaclobjtype::text, d.defaclacl,
           '{}'::pg_catalog.aclitem[]
    FROM pg_catalog.pg_default_acl d
    LEFT JOIN app_schemas n ON n.oid = d.defaclnamespace
    WHERE d.defaclnamespace = 0 OR n.oid IS NOT NULL
),
grant_rows AS (
    SELECT a.kind, a.schema_name, a.name, a.detail,
           pg_catalog.jsonb_build_object(
               'acl_is_null', a.acl IS NULL,
               'entries', COALESCE((
                   SELECT pg_catalog.jsonb_agg(
                       pg_catalog.jsonb_build_object(
                           'grantor', g.grantor,
                           'grantee', g.grantee,
                           'is_public', g.is_public,
                           'privilege', g.privilege,
                           'grantable', g.grantable
                       )
                       ORDER BY g.grantor COLLATE "C",
                                g.grantee COLLATE "C",
                                g.is_public,
                                g.privilege COLLATE "C",
                                g.grantable
                   )
                   FROM (
                       SELECT pg_catalog.pg_get_userbyid(x.grantor)::text AS grantor,
                              CASE WHEN x.grantee = 0 THEN 'PUBLIC'
                                   ELSE pg_catalog.pg_get_userbyid(x.grantee)::text
                              END AS grantee,
                              x.grantee = 0 AS is_public,
                              x.privilege_type AS privilege,
                              x.is_grantable AS grantable
                       FROM pg_catalog.aclexplode(
                           COALESCE(a.acl, a.fallback)
                       ) x
                   ) g
               ), '[]'::jsonb)
           ) AS data
    FROM acl_sources a
),
objects(kind, schema_name, name, detail, data) AS (
    SELECT 'schema', name, name, '',
           pg_catalog.jsonb_build_object(
               'owner', pg_catalog.pg_get_userbyid(nspowner)
           )
    FROM app_schemas

    UNION ALL

    SELECT 'relation', r.schema_name, r.name, '',
           pg_catalog.jsonb_build_object(
               'relkind', r.relkind,
               'owner', pg_catalog.pg_get_userbyid(r.relowner),
               'extension', em.extension,
               'in_app_schema', r.in_app_schema,
               'persistence', r.relpersistence,
               'options', r.reloptions,
               'rls_enabled', r.relrowsecurity,
               'rls_forced', r.relforcerowsecurity,
               'view_definition',
                   CASE WHEN r.relkind IN ('v', 'm')
                        THEN pg_catalog.pg_get_viewdef(r.oid) END
           )
    FROM relations r
    LEFT JOIN extension_members em
      ON em.classid = 'pg_catalog.pg_class'::regclass AND em.objid = r.oid

    UNION ALL

    SELECT 'routine', p.schema_name, p.name, p.identity_args,
           pg_catalog.jsonb_build_object(
               'kind', p.prokind,
               'owner', pg_catalog.pg_get_userbyid(p.proowner),
               'extension', em.extension,
               'language', l.lanname,
               'result', CASE WHEN p.prokind = 'a'
                              THEN pg_catalog.format_type(p.prorettype, NULL)
                              ELSE pg_catalog.pg_get_function_result(p.oid)
                         END,
               'security_definer', p.prosecdef,
               'volatility', p.provolatile,
               'leakproof', p.proleakproof,
               'strict', p.proisstrict,
               'parallel', p.proparallel,
               'returns_set', p.proretset,
               'configuration', p.proconfig,
               'definition',
                   CASE WHEN p.prokind <> 'a'
                        THEN pg_catalog.pg_get_functiondef(p.oid) END,
               'aggregate',
                   CASE WHEN p.prokind = 'a' THEN (
                       SELECT pg_catalog.jsonb_build_object(
                           'kind', ag.aggkind,
                           'number_direct_args', ag.aggnumdirectargs,
                           'transition_type', ag.transition_type,
                           'transition_space', ag.transition_space,
                           'transition_function', ag.transition_function,
                           'final_function', ag.final_function,
                           'combine_function', ag.combine_function,
                           'serial_function', ag.serial_function,
                           'deserial_function', ag.deserial_function,
                           'moving_transition_type', ag.moving_transition_type,
                           'moving_transition_space', ag.moving_transition_space,
                           'moving_transition_function', ag.moving_transition_function,
                           'moving_inverse_function', ag.moving_inverse_function,
                           'moving_final_function', ag.moving_final_function,
                           'sort_operator', ag.sort_operator,
                           'final_modify', ag.final_modify,
                           'moving_final_modify', ag.moving_final_modify,
                           'final_extra', ag.final_extra,
                           'moving_final_extra', ag.moving_final_extra,
                           'initial_condition', ag.initial_condition,
                           'moving_initial_condition', ag.moving_initial_condition
                       )
                       FROM aggregates ag
                       WHERE ag.oid = p.oid
                   ) END
           )
    FROM routines p
    JOIN pg_catalog.pg_language l ON l.oid = p.prolang
    LEFT JOIN extension_members em
      ON em.classid = 'pg_catalog.pg_proc'::regclass AND em.objid = p.oid

    UNION ALL

    SELECT 'policy', r.schema_name, r.name, p.polname::text,
           pg_catalog.jsonb_build_object(
               'command', p.polcmd,
               'permissive', p.polpermissive,
               'roles', (
                   SELECT pg_catalog.jsonb_agg(
                       pg_catalog.jsonb_build_object(
                           'name', role_name,
                           'is_public', is_public
                       )
                       ORDER BY role_name COLLATE "C", is_public
                   )
                   FROM (
                       SELECT CASE WHEN role_oid = 0 THEN 'PUBLIC'
                                   ELSE pg_catalog.pg_get_userbyid(role_oid)::text
                              END AS role_name,
                              role_oid = 0 AS is_public
                       FROM unnest(p.polroles) AS role_ids(role_oid)
                   ) roles
               ),
               'using', pg_catalog.pg_get_expr(p.polqual, r.oid),
               'with_check', pg_catalog.pg_get_expr(p.polwithcheck, r.oid)
           )
    FROM pg_catalog.pg_policy p
    JOIN relations r ON r.oid = p.polrelid
    WHERE r.in_app_schema
       OR (r.schema_name = 'storage' AND starts_with(p.polname::text, 'portal_'))

    UNION ALL

    SELECT 'trigger', r.schema_name, r.name, t.tgname::text,
           pg_catalog.jsonb_build_object(
               'enabled', t.tgenabled,
               'internal', t.tgisinternal,
               'function_schema', n.nspname,
               'function_name', p.proname,
               'function_identity_args',
                   pg_catalog.pg_get_function_identity_arguments(p.oid),
               'definition', pg_catalog.pg_get_triggerdef(t.oid)
           )
    FROM pg_catalog.pg_trigger t
    JOIN relations r ON r.oid = t.tgrelid
    JOIN pg_catalog.pg_proc p ON p.oid = t.tgfoid
    JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
    WHERE r.in_app_schema OR p.pronamespace IN (SELECT oid FROM app_schemas)

    UNION ALL

    SELECT 'constraint', r.schema_name, r.name, c.conname::text,
           pg_catalog.jsonb_build_object(
               'type', c.contype,
               'validated', c.convalidated,
               'deferrable', c.condeferrable,
               'initially_deferred', c.condeferred,
               'definition', pg_catalog.pg_get_constraintdef(c.oid)
           )
    FROM pg_catalog.pg_constraint c
    JOIN relations r ON r.oid = c.conrelid AND r.in_app_schema

    UNION ALL

    SELECT 'index', r.schema_name, r.name, idx.relname::text,
           pg_catalog.jsonb_build_object(
               'unique', i.indisunique,
               'primary', i.indisprimary,
               'valid', i.indisvalid,
               'ready', i.indisready,
               'definition', pg_catalog.pg_get_indexdef(i.indexrelid)
           )
    FROM pg_catalog.pg_index i
    JOIN relations r ON r.oid = i.indrelid AND r.in_app_schema
    JOIN pg_catalog.pg_class idx ON idx.oid = i.indexrelid

    UNION ALL

    SELECT 'sequence', r.schema_name, r.name, '',
           pg_catalog.jsonb_build_object(
               'owner', pg_catalog.pg_get_userbyid(r.relowner),
               'type', pg_catalog.format_type(s.seqtypid, NULL),
               'start', s.seqstart,
               'increment', s.seqincrement,
               'minimum', s.seqmin,
               'maximum', s.seqmax,
               'cache', s.seqcache,
               'cycle', s.seqcycle
           )
    FROM pg_catalog.pg_sequence s
    JOIN relations r ON r.oid = s.seqrelid AND r.in_app_schema

    UNION ALL

    SELECT 'extension', n.nspname::text, e.extname::text, '',
           pg_catalog.jsonb_build_object(
               'version', e.extversion,
               'owner', pg_catalog.pg_get_userbyid(e.extowner),
               'relocatable', e.extrelocatable
           )
    FROM pg_catalog.pg_extension e
    JOIN pg_catalog.pg_namespace n ON n.oid = e.extnamespace
)
SELECT pg_catalog.jsonb_pretty(
    pg_catalog.jsonb_build_object(
        'format_version', 1,
        'scope', pg_catalog.jsonb_build_object(
            'application_schemas', pg_catalog.jsonb_build_array('public', 'private'),
            'boundary_relations', (
                SELECT pg_catalog.jsonb_agg(
                    schema_name || '.' || relation_name
                    ORDER BY schema_name COLLATE "C", relation_name COLLATE "C"
                )
                FROM boundary
            ),
            'extensions',
                'Installed extension headers and membership for inventoried relations and routines.',
            'limits', pg_catalog.jsonb_build_array(
                'Schema membership is a discovery boundary. Owner and extension fields describe catalogue ownership.',
                'Managed-schema coverage is limited to the named boundary relations, project-routine triggers and portal-prefixed Storage policies.',
                'Grant entries show object ACLs with built-in defaults and future-object default ACL records. Missing column ACL rows mean no stored column ACL.',
                'Role inheritance, runtime-generated Supabase grants, actual actor visibility and current external consumers require separate evidence.',
                'Routine identity uses schema, name and identity arguments. Aggregate implementations, scheduler state and dynamic SQL dependencies require separate inventory.'
            )
        ),
        'objects', COALESCE((
            SELECT pg_catalog.jsonb_agg(
                pg_catalog.jsonb_build_object(
                    'kind', kind, 'schema', schema_name, 'name', name,
                    'detail', detail, 'data', data
                )
                ORDER BY kind COLLATE "C",
                         schema_name COLLATE "C",
                         name COLLATE "C",
                         detail COLLATE "C",
                         data::text COLLATE "C"
            )
            FROM objects
        ), '[]'::jsonb),
        'grants', COALESCE((
            SELECT pg_catalog.jsonb_agg(
                pg_catalog.jsonb_build_object(
                    'kind', kind,
                    'schema', NULLIF(schema_name, ''),
                    'name', name,
                    'detail', detail,
                    'data', data
                )
                ORDER BY kind COLLATE "C",
                         schema_name COLLATE "C",
                         name COLLATE "C",
                         detail COLLATE "C",
                         data::text COLLATE "C"
            )
            FROM grant_rows
        ), '[]'::jsonb)
    )
);

ROLLBACK;
