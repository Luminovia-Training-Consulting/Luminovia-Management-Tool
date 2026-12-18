//! Ported from `scripts/sql-calculation-db-tests.mjs` and
//! `scripts/sql-calculation-inventory.mjs`.
//! Inspects active application routines, views, and generated columns in a
//! disposable migrated database and verifies the arithmetic/numeric/aggregate
//! fingerprint baseline against `scripts/sql-calculation-baseline.json`.

use std::collections::BTreeMap;
use std::fs;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::with_default_test_database;
use crate::qa::util::{sha256_hex, test_workspace_root};

// pg_catalog only makes type names stable regardless of the caller's search_path.
const CATALOGUE_SQL: &str = r#"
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
commit;"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CalculationSignals {
    arithmetic: bool,
    numeric: bool,
    aggregate: bool,
    temporal: bool,
    dynamic: bool,
    writes: bool,
    locks: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CalculationEntry {
    kind: String,
    identity: String,
    sha256: String,
    signals: CalculationSignals,
    #[serde(flatten)]
    metadata: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct CalculationDiff {
    added: Vec<String>,
    changed: Vec<String>,
    removed: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CalculationReview {
    formula: BTreeMap<String, Vec<String>>,
    aggregate_only: BTreeMap<String, Vec<String>>,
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
                    tail.starts_with(b"rowtype") && tail.get(7).is_none_or(|b| !is_word_byte(*b));
                let starts_type =
                    tail.starts_with(b"type") && tail.get(4).is_none_or(|b| !is_word_byte(*b));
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
                && lower.get(j + 4).is_none_or(|b| !is_word_byte(*b)))
                || (word == b"delete"
                    && lower[j..].starts_with(b"from")
                    && lower.get(j + 4).is_none_or(|b| !is_word_byte(*b)))
                || (word == b"merge"
                    && lower[j..].starts_with(b"into")
                    && lower.get(j + 4).is_none_or(|b| !is_word_byte(*b)))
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
                        && lower.get(m + 3).is_none_or(|b| !is_word_byte(*b))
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
    if words.iter().any(|w| {
        (w.starts_with("pg_advisory_") && w.len() > "pg_advisory_".len())
            || (w.starts_with("pg_try_advisory_") && w.len() > "pg_try_advisory_".len())
    }) {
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

fn signals_for(definition: &str) -> CalculationSignals {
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

fn inspect_calculations_from_rows(rows: &str) -> Result<Vec<CalculationEntry>, QaError> {
    if rows.trim().is_empty() {
        return Err(QaError::new(
            "Empty application catalogue. Check the migration replay.",
        ));
    }
    let mut out = Vec::new();
    for line in rows.lines().filter(|l| !l.trim().is_empty()) {
        let raw: RawCatalogueRow = serde_json::from_str(line)?;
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

fn calculation_baseline(inventory: &[CalculationEntry]) -> BTreeMap<String, String> {
    inventory
        .iter()
        .filter(|e| e.signals.arithmetic || e.signals.numeric || e.signals.aggregate)
        .map(|e| (format!("{} {}", e.kind, e.identity), e.sha256.clone()))
        .collect()
}

fn compare_calculations(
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

fn calculation_review(inventory: &[CalculationEntry]) -> CalculationReview {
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

#[tokio::test]
async fn db_sql_calculation() {
    if !qa::require_portal_test_mode("db_sql_calculation") {
        return;
    }

    with_default_test_database("sql_calculations", |db| async move {
        let rows = db.sql(CATALOGUE_SQL).await?;
        let inventory = inspect_calculations_from_rows(&rows)?;
        let current = calculation_baseline(&inventory);

        let baseline_path = test_workspace_root().join("scripts/sql-calculation-baseline.json");
        let baseline_raw = fs::read_to_string(&baseline_path).map_err(|err| {
            QaError::new(format!(
                "Failed to read {}: {err}",
                baseline_path.display()
            ))
        })?;
        let previous: BTreeMap<String, String> = serde_json::from_str(&baseline_raw)?;
        let diff = compare_calculations(&previous, &current);
        assert_eq!(
            diff,
            CalculationDiff::default(),
            "Review SQL formula candidates, shrink retired entries and verify changed definitions before updating scripts/sql-calculation-baseline.json.\n{}",
            serde_json::to_string_pretty(&diff)?
        );
        println!(
            "PASS {} arithmetic/numeric/aggregate candidates in {} active SQL objects.",
            current.len(),
            inventory.len()
        );
        Ok(())
    })
    .await
    .expect("db_sql_calculation failed");
}

#[test]
fn sql_calculation_signals_and_review_classification() {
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
    assert!(!projection.temporal);
    assert!(signals_for("execute 'select 1'").dynamic);
    assert!(signals_for("select date_trunc('day', now())").temporal);

    let raw = [
        serde_json::json!({"kind": "function", "identity": "private.payment()", "definition": "select sum(amount) from items", "metadata": {"volatility": "s"}}),
        serde_json::json!({"kind": "function", "identity": "private.share()", "definition": "select sum(amount) / 2", "metadata": {"volatility": "i"}}),
        serde_json::json!({"kind": "function", "identity": "private.dynamic()", "definition": "execute sql; select count(*)", "metadata": {"volatility": "s"}}),
        serde_json::json!({"kind": "function", "identity": "private.scope()", "definition": "select user_id from users"}),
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
}
