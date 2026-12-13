-- Export effective application-routine permissions from the project-owned
-- disposable replay. Select the replay connection before running:
-- psql -X -qAt -f scripts/revamp/catalogue-routine-access.sql
-- Stdout contains one deterministic JSON document. The query reads catalogue
-- metadata only and does not change database state.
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

WITH expected_roles(role_name) AS (
    VALUES ('anon'::text), ('authenticated'::text), ('service_role'::text)
),
role_catalogue AS (
    SELECT r.rolname::text AS role_name,
           r.oid AS role_oid,
           r.rolcanlogin AS login,
           r.rolbypassrls AS bypassrls
    FROM pg_catalog.pg_roles r
    JOIN expected_roles e ON e.role_name = r.rolname
),
application_schemas AS (
    SELECT n.oid, n.nspname::text AS schema_name
    FROM pg_catalog.pg_namespace n
    WHERE n.nspname IN ('public', 'private')
),
routines AS (
    SELECT p.oid AS routine_oid,
           n.schema_name,
           p.proname::text AS routine_name,
           p.prokind::text AS routine_kind,
           pg_catalog.pg_get_function_identity_arguments(p.oid) AS identity_args,
           p.prosecdef AS security_definer
    FROM pg_catalog.pg_proc p
    JOIN application_schemas n ON n.oid = p.pronamespace
    WHERE p.prokind IN ('f', 'w', 'a', 'p')
),
role_rows AS (
    SELECT e.role_name,
           r.role_oid,
           r.login,
           r.bypassrls,
           (r.role_oid IS NOT NULL) AS role_exists
    FROM expected_roles e
    LEFT JOIN role_catalogue r USING (role_name)
),
schema_access AS (
    SELECT rr.role_name,
           s.schema_name,
           rr.role_exists,
           CASE WHEN rr.role_oid IS NULL THEN NULL
                ELSE pg_catalog.has_schema_privilege(
                    rr.role_oid, s.oid, 'USAGE'
                )
           END AS schema_usage
    FROM role_rows rr
    CROSS JOIN application_schemas s
),
routine_access AS (
    SELECT rr.role_name,
           rt.schema_name,
           rt.routine_name,
           rt.identity_args,
           rt.routine_kind,
           rr.role_exists,
           rt.security_definer,
           CASE WHEN rr.role_oid IS NULL THEN NULL
                ELSE pg_catalog.has_function_privilege(
                    rr.role_oid, rt.routine_oid, 'EXECUTE'
                )
           END AS routine_execute
    FROM role_rows rr
    CROSS JOIN routines rt
)
SELECT pg_catalog.jsonb_pretty(
    pg_catalog.jsonb_build_object(
        'format_version', 1,
        'scope', pg_catalog.jsonb_build_object(
            'application_schemas', pg_catalog.jsonb_build_array('public', 'private'),
            'expected_roles', pg_catalog.jsonb_build_array(
                'anon', 'authenticated', 'service_role'
            ),
            'routine_kinds', pg_catalog.jsonb_build_array(
                'f', 'w', 'a', 'p'
            ),
            'limits', pg_catalog.jsonb_build_array(
                'Routine EXECUTE and containing-schema USAGE are reported separately; these checks do not by themselves establish that a routine is invocable.',
                'Privilege checks report privileges available to the named role, including applicable PUBLIC grants and privileges available through current role inheritance.',
                'Missing expected roles are emitted with role_exists false and NULL privilege and role-attribute results.',
                'login and bypassrls are raw attributes of the named role. No session role changes are evaluated.',
                'Privilege functions accept role and object OIDs internally; OIDs are not included in output.',
                'These catalogue results do not establish PostgREST routability, HTTP exposure, row-level security decisions, or authorization for a particular request.'
            )
        ),
        'roles', COALESCE((
            SELECT pg_catalog.jsonb_agg(
                pg_catalog.jsonb_build_object(
                    'role', role_name,
                    'exists', role_exists,
                    'login', login,
                    'bypassrls', bypassrls
                )
                ORDER BY role_name COLLATE "C"
            )
            FROM role_rows
        ), '[]'::jsonb),
        'schema_usage', COALESCE((
            SELECT pg_catalog.jsonb_agg(
                pg_catalog.jsonb_build_object(
                    'role', role_name,
                    'schema', schema_name,
                    'role_exists', role_exists,
                    'usage', schema_usage
                )
                ORDER BY role_name COLLATE "C", schema_name COLLATE "C"
            )
            FROM schema_access
        ), '[]'::jsonb),
        'routine_execute', COALESCE((
            SELECT pg_catalog.jsonb_agg(
                pg_catalog.jsonb_build_object(
                    'role', role_name,
                    'schema', schema_name,
                    'routine', routine_name,
                    'identity_arguments', identity_args,
                    'kind', routine_kind,
                    'role_exists', role_exists,
                    'execute', routine_execute,
                    'security_definer', security_definer
                )
                ORDER BY role_name COLLATE "C",
                         schema_name COLLATE "C",
                         routine_name COLLATE "C",
                         identity_args COLLATE "C",
                         routine_kind COLLATE "C"
            )
            FROM routine_access
        ), '[]'::jsonb)
    )
);

ROLLBACK;
