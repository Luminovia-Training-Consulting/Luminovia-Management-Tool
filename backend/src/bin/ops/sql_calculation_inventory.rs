//! SQL calculation heuristic inventory, baseline comparison, and triage.
//! Ported from `scripts/sql-calculation-inventory.mjs` and
//! `scripts/runtime-sql-calculation-inventory.test.mjs`.

use std::collections::BTreeMap;

use luminovia_backend::hex::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const CATALOGUE_SQL: &str = r#"
start transaction read only;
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
commit;"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalculationSignals {
    pub arithmetic: bool,
    pub numeric: bool,
    pub aggregate: bool,
    pub temporal: bool,
    pub dynamic: bool,
    pub writes: bool,
    pub locks: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalculationEntry {
    pub kind: String,
    pub identity: String,
    pub sha256: String,
    pub signals: CalculationSignals,
    #[serde(flatten)]
    pub metadata: Map<String, Value>,
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalculationDiff {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalculationReview {
    pub formula: BTreeMap<String, Vec<String>>,
    pub aggregate_only: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct RawCatalogueRow {
    kind: String,
    identity: String,
    definition: String,
    #[serde(default)]
    metadata: Map<String, Value>,
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn mask_literals_and_comments(definition: &str) -> String {
    let bytes = definition.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        if b == b'\'' || b == b'"' {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == quote {
                    if i + 1 < len && bytes[i + 1] == quote {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += definition[i..].chars().next().map_or(1, char::len_utf8);
            }
            out.push_str("operand");
        } else if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            out.push(' ');
        } else if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += definition[i..].chars().next().map_or(1, char::len_utf8);
            }
            i = (i + 2).min(len);
            out.push(' ');
        } else {
            let ch = definition[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn strip_select_star(masked: &str) -> String {
    let lower = masked.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out = String::with_capacity(masked.len());
    let mut i = 0;
    while i < bytes.len() {
        let at_word_start = i == 0 || !is_word_byte(bytes[i - 1]);
        let kw_len = if at_word_start && bytes[i..].starts_with(b"select") {
            6
        } else if at_word_start && bytes[i..].starts_with(b"returning") {
            9
        } else {
            0
        };
        if kw_len > 0 && bytes.get(i + kw_len).is_some_and(u8::is_ascii_whitespace) {
            let mut j = i + kw_len;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if bytes[j..].starts_with(b"distinct")
                && bytes.get(j + 8).is_some_and(u8::is_ascii_whitespace)
            {
                j += 8;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
            }
            if bytes.get(j) == Some(&b'*') {
                out.push(' ');
                i = j + 1;
                continue;
            }
        }
        let ch = masked[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn has_arithmetic(lower: &[u8]) -> bool {
    let len = lower.len();
    for i in 0..len {
        let left = lower[i];
        if !(is_word_byte(left) || left == b')' || left == b']') {
            continue;
        }
        let mut j = i + 1;
        while j < len && lower[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= len {
            continue;
        }
        let op = lower[j];
        let op_ok = match op {
            b'+' | b'*' | b'/' | b'^' => true,
            b'-' => lower.get(j + 1) != Some(&b'>'),
            b'%' => {
                let tail = &lower[j + 1..];
                let starts_rowtype =
                    tail.starts_with(b"rowtype") && !tail.get(7).is_some_and(|b| is_word_byte(*b));
                let starts_type =
                    tail.starts_with(b"type") && !tail.get(4).is_some_and(|b| is_word_byte(*b));
                !starts_rowtype && !starts_type
            }
            _ => false,
        };
        if !op_ok {
            continue;
        }
        let mut k = j + 1;
        while k < len && lower[k].is_ascii_whitespace() {
            k += 1;
        }
        if let Some(&right) = lower.get(k)
            && (is_word_byte(right) || right == b'$' || right == b'(')
        {
            return true;
        }
    }
    false
}

fn token_words(lower: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if is_word_byte(bytes[i]) {
            let start = i;
            while i < bytes.len() && is_word_byte(bytes[i]) {
                i += 1;
            }
            words.push(&lower[start..i]);
        } else {
            i += 1;
        }
    }
    words
}

fn has_call(lower: &[u8], names: &[&str]) -> bool {
    let len = lower.len();
    let mut i = 0;
    while i < len {
        if is_word_byte(lower[i]) {
            let start = i;
            while i < len && is_word_byte(lower[i]) {
                i += 1;
            }
            if let Ok(word) = std::str::from_utf8(&lower[start..i])
                && names.contains(&word)
            {
                let mut j = i;
                while j < len && lower[j].is_ascii_whitespace() {
                    j += 1;
                }
                if lower.get(j) == Some(&b'(') {
                    return true;
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

fn has_writes(lower: &[u8]) -> bool {
    let len = lower.len();
    let mut i = 0;
    while i < len {
        if is_word_byte(lower[i]) {
            let start = i;
            while i < len && is_word_byte(lower[i]) {
                i += 1;
            }
            let word = &lower[start..i];
            let mut j = i;
            while j < len && lower[j].is_ascii_whitespace() {
                j += 1;
            }
            if j == i {
                continue;
            }
            if (word == b"insert"
                && lower[j..].starts_with(b"into")
                && !lower.get(j + 4).is_some_and(|b| is_word_byte(*b)))
                || (word == b"delete"
                    && lower[j..].starts_with(b"from")
                    && !lower.get(j + 4).is_some_and(|b| is_word_byte(*b)))
                || (word == b"merge"
                    && lower[j..].starts_with(b"into")
                    && !lower.get(j + 4).is_some_and(|b| is_word_byte(*b)))
            {
                return true;
            }
            if word == b"update" {
                let mut k = j;
                while k < len && (is_word_byte(lower[k]) || lower[k] == b'.') {
                    k += 1;
                }
                if k > j {
                    let mut m = k;
                    while m < len && lower[m].is_ascii_whitespace() {
                        m += 1;
                    }
                    if m > k
                        && lower[m..].starts_with(b"set")
                        && !lower.get(m + 3).is_some_and(|b| is_word_byte(*b))
                    {
                        return true;
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

fn has_locks(lower: &str) -> bool {
    let words = token_words(lower);
    if words
        .iter()
        .any(|w| w.starts_with("pg_advisory_") || w.starts_with("pg_try_advisory_"))
    {
        return true;
    }
    for win in words.windows(2) {
        if win == ["lock", "table"] || win == ["for", "update"] || win == ["for", "share"] {
            return true;
        }
    }
    for win in words.windows(3) {
        if win == ["for", "key", "share"] {
            return true;
        }
    }
    for win in words.windows(4) {
        if win == ["for", "no", "key", "update"] {
            return true;
        }
    }
    false
}

pub fn signals_for(definition: &str) -> CalculationSignals {
    let masked = mask_literals_and_comments(definition);
    let code = strip_select_star(&masked);
    let lower = code.to_ascii_lowercase();
    let lower_bytes = lower.as_bytes();
    let words = token_words(&lower);

    CalculationSignals {
        arithmetic: has_arithmetic(lower_bytes),
        numeric: has_call(
            lower_bytes,
            &[
                "round", "trunc", "ceil", "ceiling", "floor", "abs", "mod", "power", "sqrt", "div",
                "sign",
            ],
        ),
        aggregate: has_call(
            lower_bytes,
            &[
                "sum",
                "avg",
                "min",
                "max",
                "count",
                "percentile_cont",
                "percentile_disc",
                "stddev",
                "variance",
            ],
        ),
        temporal: has_call(
            lower_bytes,
            &[
                "extract",
                "date_part",
                "date_trunc",
                "age",
                "make_interval",
                "generate_series",
            ],
        ),
        dynamic: words.contains(&"execute"),
        writes: has_writes(lower_bytes),
        locks: has_locks(&lower),
    }
}

pub fn inspect_calculations_from_rows(rows: &str) -> Result<Vec<CalculationEntry>, String> {
    if rows.trim().is_empty() {
        return Err("Empty application catalogue. Check the migration replay.".to_owned());
    }
    let mut out = Vec::new();
    for line in rows.lines().filter(|l| !l.trim().is_empty()) {
        let raw: RawCatalogueRow =
            serde_json::from_str(line).map_err(|e| format!("Invalid catalogue row JSON: {e}"))?;
        let signals = signals_for(&raw.definition);
        let sha256 = sha256_hex(raw.definition.as_bytes());
        out.push(CalculationEntry {
            kind: raw.kind,
            identity: raw.identity,
            sha256,
            signals,
            metadata: raw.metadata,
        });
    }
    Ok(out)
}

pub fn calculation_baseline(inventory: &[CalculationEntry]) -> BTreeMap<String, String> {
    inventory
        .iter()
        .filter(|e| e.signals.arithmetic || e.signals.numeric || e.signals.aggregate)
        .map(|e| (format!("{} {}", e.kind, e.identity), e.sha256.clone()))
        .collect()
}

#[cfg(test)]
pub fn compare_calculations(
    previous: &BTreeMap<String, String>,
    current: &BTreeMap<String, String>,
) -> CalculationDiff {
    let added = current
        .keys()
        .filter(|k| !previous.contains_key(*k))
        .cloned()
        .collect();
    let changed = current
        .iter()
        .filter(|(k, v)| previous.get(*k).is_some_and(|prev| prev != *v))
        .map(|(k, _)| k.clone())
        .collect();
    let removed = previous
        .keys()
        .filter(|k| !current.contains_key(*k))
        .cloned()
        .collect();
    CalculationDiff {
        added,
        changed,
        removed,
    }
}

pub fn calculation_review(inventory: &[CalculationEntry]) -> CalculationReview {
    let mut review = CalculationReview::default();
    for entry in inventory {
        let group = if entry.signals.arithmetic || entry.signals.numeric {
            &mut review.formula
        } else if entry.signals.aggregate {
            &mut review.aggregate_only
        } else {
            continue;
        };
        let volatility = entry.metadata.get("volatility").and_then(Value::as_str);
        let bucket = if entry.kind != "function"
            || entry.signals.dynamic
            || entry.signals.locks
            || entry.signals.writes
        {
            "needsContext"
        } else if volatility == Some("i") {
            "immutable"
        } else if volatility == Some("s") {
            "stable"
        } else {
            "needsContext"
        };
        group
            .entry(bucket.to_owned())
            .or_default()
            .push(format!("{} {}", entry.kind, entry.identity));
    }
    review
}

pub async fn run_sql_calculation_inventory(args: &[String]) -> std::process::ExitCode {
    let mode = match args {
        [] => "--baseline",
        [flag] if matches!(flag.as_str(), "--inventory" | "--baseline" | "--review") => {
            flag.as_str()
        }
        _ => {
            eprintln!(
                "Usage: luminovia-ops --sql-calculation-inventory [--inventory | --baseline | --review]"
            );
            return std::process::ExitCode::FAILURE;
        }
    };
    let res = super::ops_db::with_disposable_database("sql_calculations", |db| async move {
        let rows = db.sql(CATALOGUE_SQL).await?;
        let inventory = inspect_calculations_from_rows(&rows)?;
        let out = match mode {
            "--inventory" => serde_json::to_string_pretty(&inventory),
            "--review" => serde_json::to_string_pretty(&calculation_review(&inventory)),
            _ => serde_json::to_string_pretty(&calculation_baseline(&inventory)),
        }
        .map_err(|e| e.to_string())?;
        Ok(out)
    })
    .await;
    match res {
        Ok(out) => {
            println!("{out}");
            std::process::ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formula_indicators_separate_calculations_from_projections() {
        for expr in [
            "amount*factor",
            "(base + tax)/100",
            "rate-1",
            "x%2",
            "gross::numeric / $1",
        ] {
            assert!(signals_for(expr).arithmetic, "{expr}");
        }
        assert!(signals_for("pg_catalog.round(amount, 2)").numeric);
        let projection = signals_for(
            r#"
            -- net * 1.2
            /* tax / 100 */
            declare row private.jobs%rowtype;
            select * into row from private.jobs;
            select count(*), sum(price), payload->>'foo', 'don''t round(total + 1)'
              from records where label like '50%';
            "#,
        );
        assert!(!projection.arithmetic);
        assert!(!projection.numeric);
        assert!(projection.aggregate);
        assert!(signals_for("execute 'select 1'").dynamic);
    }

    #[test]
    fn replay_metadata_keeps_overloads_redacts_sql_and_detects_changes() {
        let make_rows = |price: i32, ty: &str| {
            [
                json!({"kind": "function", "identity": "public.total(integer)", "definition": format!("select {price} * amount")}),
                json!({"kind": "function", "identity": format!("public.total({ty})"), "definition": "select round(price)"}),
                json!({"kind": "view", "identity": "private.sums", "definition": "select sum(secret) from ledger"}),
            ]
            .into_iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join("\n")
        };

        let rows = inspect_calculations_from_rows(&make_rows(1, "numeric")).unwrap();
        assert_eq!(rows.len(), 3);
        let dumped = serde_json::to_string(&rows).unwrap();
        assert!(!dumped.contains("secret"));
        assert!(!dumped.contains("select"));
        assert!(!dumped.contains("definition"));

        let previous = calculation_baseline(&rows);
        assert_eq!(previous.len(), 3);
        let current =
            calculation_baseline(&inspect_calculations_from_rows(&make_rows(2, "bigint")).unwrap());
        assert_eq!(
            compare_calculations(&previous, &current),
            CalculationDiff {
                added: vec!["function public.total(bigint)".to_owned()],
                changed: vec!["function public.total(integer)".to_owned()],
                removed: vec!["function public.total(numeric)".to_owned()],
            }
        );
        let err = inspect_calculations_from_rows("").unwrap_err();
        assert!(err.contains("Empty application catalogue"));
    }

    #[test]
    fn aggregate_only_payment_totals_cannot_change_unnoticed_or_count_twice() {
        let raw = [
            json!({"kind": "function", "identity": "private.payment()", "definition": "select sum(amount) from items", "metadata": {"volatility": "s"}}),
            json!({"kind": "function", "identity": "private.share()", "definition": "select sum(amount) / 2", "metadata": {"volatility": "i"}}),
            json!({"kind": "function", "identity": "private.dynamic()", "definition": "execute sql; select count(*)", "metadata": {"volatility": "s"}}),
            json!({"kind": "function", "identity": "private.scope()", "definition": "select user_id from users"}),
        ]
        .into_iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n");

        let rows = inspect_calculations_from_rows(&raw).unwrap();
        let review = calculation_review(&rows);
        assert_eq!(
            review.formula.get("immutable").unwrap(),
            &vec!["function private.share()".to_owned()]
        );
        assert_eq!(
            review.aggregate_only.get("stable").unwrap(),
            &vec!["function private.payment()".to_owned()]
        );
        assert_eq!(
            review.aggregate_only.get("needsContext").unwrap(),
            &vec!["function private.dynamic()".to_owned()]
        );

        let previous = calculation_baseline(&rows);
        let diff = compare_calculations(&previous, &calculation_baseline(&rows[1..]));
        assert_eq!(diff.removed, vec!["function private.payment()".to_owned()]);
    }
}
