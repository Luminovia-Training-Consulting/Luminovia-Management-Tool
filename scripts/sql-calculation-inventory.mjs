/**
 * Inspect a disposable migration replay. Never print SQL bodies, literal
 * values, customer records or OIDs. A hit is a review lead, not permission
 * to move a transaction, relax a constraint or retire a migration.
 */
import {createHash} from "node:crypto";

// pg_catalog only makes type names stable regardless of the caller's search_path.
const catalogue = `
begin read only;
set local search_path = pg_catalog;
with objects as (
  select case when p.prokind = 'p' then 'procedure'
              when p.prorettype = 'trigger'::regtype then 'trigger function'
              else 'function' end as kind,
         p.oid::regprocedure::text as identity,
         pg_get_functiondef(p.oid) as definition,
         jsonb_build_object(
           'arguments', pg_get_function_identity_arguments(p.oid),
           'returns', pg_get_function_result(p.oid),
           'owner', pg_get_userbyid(p.proowner),
           'securityDefiner', p.prosecdef,
           'volatility', p.provolatile,
           'authenticatedExecute', has_function_privilege('authenticated', p.oid, 'execute'),
           'anonExecute', has_function_privilege('anon', p.oid, 'execute'),
           'triggers', (select jsonb_agg(format('%s.%I', t.tgrelid::regclass, t.tgname)
                                         order by t.tgrelid::regclass::text collate "C", t.tgname collate "C")
                        from pg_trigger t where t.tgfoid = p.oid and not t.tgisinternal)
         ) as metadata
  from pg_proc p join pg_namespace n on n.oid = p.pronamespace
  where n.nspname in ('private','public') and p.prokind in ('f','p','w')
    and not exists (select from pg_depend d where d.classid = 'pg_proc'::regclass
                    and d.objid = p.oid and d.deptype = 'e')
  union all
  select case when c.relkind = 'm' then 'materialized view' else 'view' end,
         c.oid::regclass::text, pg_get_viewdef(c.oid), '{}'::jsonb
  from pg_class c join pg_namespace n on n.oid = c.relnamespace
  where n.nspname in ('private','public') and c.relkind in ('v','m')
    and not exists (select from pg_depend d where d.classid = 'pg_class'::regclass
                    and d.objid = c.oid and d.deptype = 'e')
  union all
  select 'generated column', format('%s.%I', c.oid::regclass, a.attname),
         pg_get_expr(d.adbin,d.adrelid), '{}'::jsonb
  from pg_attribute a join pg_class c on c.oid = a.attrelid
  join pg_namespace n on n.oid = c.relnamespace
  join pg_attrdef d on d.adrelid = a.attrelid and d.adnum = a.attnum
  where n.nspname in ('private','public') and a.attgenerated <> ''
    and not exists (select from pg_depend e where e.classid = 'pg_class'::regclass
                    and e.objid = c.oid and e.deptype = 'e')
)
select row_to_json(objects) from objects order by kind collate "C", identity collate "C";
commit;`;

// Heuristic only. Leave dollar-quoted function bodies visible. Mask typical
// strings/comments before testing operators (JSON ->>, SELECT *, count(*),
// LIKE patterns and %rowtype are especially common in this catalogue).
export function signalsFor(definition) {
    const code = definition
        .replace(/'(?:''|[^'])*'|"(?:""|[^"])*"|--[^\n]*|\/\*[\s\S]*?\*\//g,
            (token) => token.startsWith("'") || token.startsWith('"') ? "operand" : " ")
        .replace(/\b(?:select|returning)\s+(?:distinct\s+)?\*/gi, " ");
    return {
        arithmetic: /[\w)\]]\s*(?:[+*/^]|-(?!>)|%(?!rowtype\b|type\b))\s*[\w$(]/i.test(code),
        numeric: /\b(?:round|trunc|ceil|ceiling|floor|abs|mod|power|sqrt|div|sign)\s*\(/i.test(code),
        aggregate: /\b(?:sum|avg|min|max|count|percentile_cont|percentile_disc|stddev|variance)\s*\(/i.test(code),
        temporal: /\b(?:extract|date_part|date_trunc|age|make_interval|generate_series)\s*\(/i.test(code),
        dynamic: /\bexecute\b/i.test(code),
        writes: /\b(?:insert\s+into|update\s+[\w.]+\s+set|delete\s+from|merge\s+into)\b/i.test(code),
        locks: /\b(?:for\s+(?:no\s+key\s+)?update|for\s+(?:key\s+)?share|lock\s+table|pg_(?:try_)?advisory_\w+)\b/i.test(code),
    };
}

/** The detailed inventory stays available even for unflagged RPCs and wrappers. */
export async function inspectCalculations(sql) {
    const rows = await sql(catalogue);
    if (!rows) throw new Error("Empty application catalogue. Check the migration replay.");
    return rows.split("\n").map((row) => {
        const {kind, identity, definition, metadata} = JSON.parse(row);
        const signals = signalsFor(definition);
        const sha256 = createHash("sha256").update(definition).digest("hex");
        return {kind, identity, sha256, signals, ...metadata};
    });
}

/** Pin identities AND content, so unrelated removals cannot hide added formulas. */
export function calculationBaseline(inventory) {
    return Object.fromEntries(inventory
        .filter(({signals}) => signals.arithmetic || signals.numeric || signals.aggregate)
        .map(({kind, identity, sha256}) => [kind + " " + identity, sha256]));
}

export function compareCalculations(previous, current) {
    return {
        added: Object.keys(current).filter((key) => !Object.hasOwn(previous, key)),
        changed: Object.keys(current).filter((key) => Object.hasOwn(previous, key) && previous[key] !== current[key]),
        removed: Object.keys(previous).filter((key) => !Object.hasOwn(current, key)),
    };
}

/** Triage by catalogue metadata. No category authorises bypassing scope checks. */
export function calculationReview(inventory) {
    const groups = {formula: {}, aggregateOnly: {}};
    for (const {kind, identity, volatility, signals} of inventory) {
        const group = signals.arithmetic || signals.numeric
            ? groups.formula
            : signals.aggregate ? groups.aggregateOnly : null;
        if (!group) continue;
        const bucket = kind !== "function" || signals.dynamic || signals.locks || signals.writes
            ? "needsContext"
            : volatility === "i" ? "immutable"
            : volatility === "s" ? "stable" : "needsContext";
        (group[bucket] ??= []).push(kind + " " + identity);
    }
    return groups;
}
