-- Export direct PostgreSQL 17 catalogue dependencies from the disposable replay.
-- psql -X -qAt -f scripts/revamp/catalogue-dependencies.sql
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
    SELECT oid FROM pg_catalog.pg_namespace WHERE nspname IN ('public', 'private')
),
boundary(schema_name, relation_name) AS (
    VALUES ('auth', 'users'), ('auth', 'audit_log_entries'),
           ('storage', 'objects'), ('storage', 'buckets')
),
relations AS (
    SELECT c.oid, c.relkind, n.nspname AS schema_name, a.oid IS NOT NULL AS in_app_schema
    FROM pg_catalog.pg_class c
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
    LEFT JOIN app_schemas a ON a.oid = n.oid
    WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
      AND (a.oid IS NOT NULL OR EXISTS (
          SELECT 1 FROM boundary b
          WHERE b.schema_name = n.nspname::text
            AND b.relation_name = c.relname::text
      ))
),
routines AS (
    SELECT p.oid
    FROM pg_catalog.pg_proc p
    JOIN app_schemas n ON n.oid = p.pronamespace
),
app_types AS (
    SELECT t.oid
    FROM pg_catalog.pg_type t
    JOIN app_schemas n ON n.oid = t.typnamespace
),
-- Restrict dependent objects. Referenced objects can be in any schema.
-- Source membership is matched without restricting pg_depend.objsubid,
-- so column-level records for application relations are included.
sources(classid, objid, view_oid, origin) AS (
    SELECT 'pg_catalog.pg_class'::regclass, oid, NULL::oid, 'direct'
    FROM relations WHERE in_app_schema
    UNION ALL
    SELECT 'pg_catalog.pg_proc'::regclass, oid, NULL::oid, 'direct'
    FROM routines
    UNION ALL
    SELECT 'pg_catalog.pg_type'::regclass, oid, NULL::oid, 'direct'
    FROM app_types
    UNION ALL
    SELECT 'pg_catalog.pg_constraint'::regclass, c.oid, NULL::oid, 'direct'
    FROM pg_catalog.pg_constraint c
    LEFT JOIN relations r ON r.oid = c.conrelid AND r.in_app_schema
    LEFT JOIN app_types t ON t.oid = c.contypid
    WHERE r.oid IS NOT NULL OR t.oid IS NOT NULL
    UNION ALL
    SELECT 'pg_catalog.pg_trigger'::regclass, t.oid, NULL::oid, 'direct'
    FROM pg_catalog.pg_trigger t
    JOIN relations r ON r.oid = t.tgrelid
    LEFT JOIN routines p ON p.oid = t.tgfoid
    WHERE (r.in_app_schema OR p.oid IS NOT NULL)
      -- PostgreSQL gives generated constraint triggers OID-derived names.
      -- In-scope constraints carry their portable dependency relationships.
      AND NOT (t.tgisinternal AND t.tgconstraint <> 0)
    UNION ALL
    SELECT 'pg_catalog.pg_policy'::regclass, p.oid, NULL::oid, 'direct'
    FROM pg_catalog.pg_policy p
    JOIN relations r ON r.oid = p.polrelid
    WHERE r.in_app_schema
       OR (r.schema_name = 'storage' AND starts_with(p.polname::text, 'portal_'))
    UNION ALL
    SELECT 'pg_catalog.pg_attrdef'::regclass, ad.oid, NULL::oid, 'column_definition'
    FROM pg_catalog.pg_attrdef ad
    JOIN relations r ON r.oid = ad.adrelid AND r.in_app_schema
    UNION ALL
    -- PostgreSQL records the view query's references against its _RETURN rule.
    SELECT 'pg_catalog.pg_rewrite'::regclass, rw.oid, r.oid, 'view_query'
    FROM pg_catalog.pg_rewrite rw
    JOIN relations r ON r.oid = rw.ev_class AND r.in_app_schema
    WHERE r.relkind IN ('v', 'm') AND rw.rulename = '_RETURN'
),
edges AS (
    SELECT s.origin,
           CASE WHEN s.view_oid IS NULL THEN d.classid
                ELSE 'pg_catalog.pg_class'::regclass::oid END AS source_classid,
           COALESCE(s.view_oid, d.objid) AS source_objid,
           CASE WHEN s.view_oid IS NULL THEN d.objsubid ELSE 0 END AS source_subid,
           d.refclassid, d.refobjid, d.refobjsubid, d.deptype
    FROM sources s
    JOIN pg_catalog.pg_depend d ON d.classid = s.classid AND d.objid = s.objid
    -- Omit the rule's relation-level links back to its own view. Keep
    -- any column-specific references, including those on that relation.
    WHERE s.view_oid IS NULL OR NOT (
        d.refclassid = 'pg_catalog.pg_class'::regclass
        AND d.refobjid = s.view_oid AND d.refobjsubid = 0
    )
),
dependency_documents AS (
    -- Use both complete object addresses to resolve overloads and column
    -- names. OIDs and internal attribute numbers stay inside the query.
    SELECT DISTINCT pg_catalog.jsonb_build_object(
        'origin', e.origin,
        'source', pg_catalog.jsonb_build_object(
            'type', src.type, 'schema', src.schema, 'name', src.name, 'identity', src.identity
        ),
        'referenced', pg_catalog.jsonb_build_object(
            'type', ref.type, 'schema', ref.schema, 'name', ref.name, 'identity', ref.identity
        ),
        'deptype', e.deptype::text
    ) AS edge
    FROM edges e
    CROSS JOIN LATERAL pg_catalog.pg_identify_object(
        e.source_classid, e.source_objid, e.source_subid
    ) AS src
    CROSS JOIN LATERAL pg_catalog.pg_identify_object(
        e.refclassid, e.refobjid, e.refobjsubid
    ) AS ref
)
SELECT pg_catalog.jsonb_pretty(pg_catalog.jsonb_build_object(
    'format_version', 1,
    'scope', pg_catalog.jsonb_build_object(
        'application_schemas', pg_catalog.jsonb_build_array('public', 'private'),
        'managed_boundary_relations', (
            SELECT pg_catalog.jsonb_agg(
                schema_name || '.' || relation_name
                ORDER BY schema_name COLLATE "C", relation_name COLLATE "C"
            )
            FROM boundary
        ),
        'limits', pg_catalog.jsonb_build_array(
            'Sources are public/private routines, types, ordinary and partitioned tables, foreign tables, views, materialized views, sequences, and their scoped definition objects.',
            'The managed boundary adds triggers that use public/private routines and portal_-prefixed Storage policies on the listed relations. Referenced objects have no schema filter.',
            'Managed sources outside the named boundary and incoming references are outside the export scope. Internal triggers linked to a constraint are omitted. Constraint edges cover constraints attached to public/private relations or types.',
            'Each edge represents a direct pg_depend record. deptype retains PostgreSQL semantics, including structural dependencies and extension membership. View-query sources are shown as their owning view, with relation-level links back to that view omitted.',
            'PostgreSQL formats identities under pg_catalog search_path. Built-in argument types can be unqualified and pinned built-ins can have no dependency record. Extension objects follow the same identity rules as other objects.',
            'The export includes catalogue-tracked references from parsed SQL routine definitions. It does not inspect string bodies or dynamic SQL, expand indirect calls, or export shared dependency records.'
        )
    ),
    'dependencies', COALESCE((
        SELECT pg_catalog.jsonb_agg(edge ORDER BY edge::text COLLATE "C")
        FROM dependency_documents
    ), '[]'::jsonb)
));

ROLLBACK;
