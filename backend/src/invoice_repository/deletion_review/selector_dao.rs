//! Compatibility boundary for the deterministic predicate notation stored in
//! review fingerprints. Only rebuilt Scope expressions reach this module.
//! Never pass plan JSON, SQL supplied by a caller or database row data here.
use super::*;
pub(super) mod academic;
#[cfg(test)]
mod academic_test_dao;
mod group;
#[cfg(test)]
mod projection_test_dao;
use group::group;
pub(super) mod appeal;
#[cfg(test)]
mod appeal_test_dao;
pub(super) mod archive;
#[cfg(test)]
mod archive_test_dao;
pub(super) mod chat;
#[cfg(test)]
mod chat_test_dao;
pub(super) mod claim_notice;
#[cfg(test)]
mod claim_notice_test_dao;
pub(super) mod course;
#[cfg(test)]
mod course_test_dao;
pub(super) mod delivery;
#[cfg(test)]
mod delivery_test_dao;
pub(super) mod document;
#[cfg(test)]
mod document_test_dao;
mod frozen;
mod notice;
#[cfg(test)]
mod notice_test_dao;
pub(super) mod request;
#[cfg(test)]
mod request_test_dao;
use sea_query::{Expr, ExprTrait};
use std::fmt::Write as _;

fn parent_keys(input: &str, alias: &str) -> Result<Option<Expr>> {
    if input.contains("y.") || (alias != "x." && input.contains("x.")) {
        return Ok(None);
    }
    let normalized;
    let rule = if alias != "x." {
        normalized = input.replace(alias, "x.");
        normalized.as_str()
    } else {
        input
    };
    if let Some(keys) = key_filter::lower(rule)? {
        return Ok(Some(keys));
    }
    if !rule
        .trim_start_matches('(')
        .starts_with("x.id = any(array[")
    {
        return Ok(None);
    }
    frozen::lower(rule)
}

// Accept only the encoding emitted by PostgreSQL quote_literal for composite
// keys. Do not treat punctuation in a key as syntax.
fn literal(input: &str) -> Result<(String, &str)> {
    let escaped = input.starts_with("E'");
    let mut rest = input.get(if escaped { 2 } else { 1 }..).ok_or(INVALID)?;
    let mut value = String::new();
    loop {
        let n = rest.find(['\'', '\\']).ok_or(INVALID)?;
        value.push_str(&rest[..n]);
        let mark = rest.as_bytes()[n];
        rest = &rest[n + 1..];
        if mark == b'\'' && !rest.starts_with('\'') {
            return Ok((value, rest));
        }
        if mark == b'\\' && (!escaped || !rest.starts_with('\\')) {
            return Err(INVALID);
        }
        value.push(mark as char);
        rest = &rest[1..];
    }
}
fn parameter(sql: &mut String, args: &mut Vec<Expr>, expr: Expr) -> Result<()> {
    if args.len() >= LIMIT {
        return Err(ReadError::TooLarge);
    }
    args.push(expr);
    write!(sql, "${}", args.len()).map_err(|_| INVALID)
}
fn list(mut input: &str) -> Result<(Vec<String>, &str)> {
    let mut items = Vec::new();
    loop {
        if items.len() >= LIMIT {
            return Err(ReadError::TooLarge);
        }
        if !input.starts_with('\'') && !input.starts_with("E'") {
            return Err(INVALID);
        }
        let (item, tail) = literal(input)?;
        items.push(item);
        let Some(next) = tail.strip_prefix(',') else {
            return Ok((items, tail));
        };
        input = next;
    }
}
/// Emit a parenthesized predicate so scope disjunctions can never escape
/// a subsequent permission, retention or FK condition. Preserve array binds
/// for large frozen key sets instead of spending one parameter per row.
pub(super) fn predicate(input: &str) -> Result<Expr> {
    if input.trim().is_empty() || input.len() > BYTES {
        return Err(INVALID);
    }
    if let Some(keys) = key_filter::lower(input)? {
        return Ok(keys);
    }
    if let Some(condition) = frozen::lower(input)? {
        return Ok(condition);
    }
    if let Some(condition) = archive::lower(input)? {
        return Ok(condition);
    }
    if let Some(condition) = course::lower(input)? {
        return Ok(condition);
    }
    if let Some(condition) = chat::lower(input)? {
        return Ok(condition);
    }
    if let Some(condition) = document::lower(input)? {
        return Ok(condition);
    }
    if let Some(condition) = request::lower(input)? {
        return Ok(condition);
    }
    if let Some(condition) = claim_notice::lower(input)? {
        return Ok(condition);
    }
    if let Some(condition) = appeal::lower(input)? {
        return Ok(condition);
    }
    if let Some(condition) = academic::lower(input)? {
        return Ok(condition);
    }
    if let Some(condition) = delivery::lower(input)? {
        return Ok(condition);
    }
    compatibility(input)
}

// Peel complete scope wrappers only. Each link still needs to match its
// entire body before it can enter a typed builder.
fn outer_column(input: &str) -> Option<(&'static str, &str)> {
    let mut body = input;
    while let Some(inner) = body.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        body = inner;
    }
    let (alias, body) = if let Some(rest) = body.strip_prefix("x.") {
        ("x", rest)
    } else {
        let rest = body.strip_prefix("y.")?;
        ("y", rest)
    };
    Some((alias, body))
}

// Nested joins and policy expressions still use the legacy notation.
fn compatibility(mut input: &str) -> Result<Expr> {
    let mut sql = String::with_capacity(input.len().min(4096));
    let mut args = Vec::new();
    sql.push('(');
    while !input.is_empty() {
        let n = input.find(['\'', ';', '$', '\0']).unwrap_or(input.len());
        let (head, rest) = input.split_at(n);
        if head.contains("--") || head.contains("/*") || head.contains("*/") {
            return Err(INVALID);
        }
        sql.push_str(head);
        if rest.is_empty() {
            break;
        }
        if !rest.starts_with('\'') {
            return Err(INVALID);
        }
        let token = if head.ends_with('E') {
            sql.pop();
            &input[n - 1..]
        } else {
            rest
        };
        if sql.ends_with("array[") {
            let (values, tail) = list(token)?;
            input = tail.strip_prefix("]::uuid[]").ok_or(INVALID)?;
            sql.truncate(sql.len() - 6);
            let ids = values.iter().map(|s| uuid(s)).collect::<Result<Vec<_>>>()?;
            parameter(
                &mut sql,
                &mut args,
                Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
            )?;
            continue;
        }
        if sql.ends_with(" in (")
            && (token.starts_with("'(")
                || token.starts_with("E'(")
                || sql.ends_with(".version_id in ("))
        {
            let (values, tail) = list(token)?;
            input = tail.strip_prefix(')').ok_or(INVALID)?;
            let array = if sql.ends_with(".version_id in (") {
                let ids = values.iter().map(|s| uuid(s)).collect::<Result<Vec<_>>>()?;
                Expr::val(ids).cast_as("text[]").cast_as("uuid[]")
            } else {
                Expr::val(values).cast_as("text[]")
            };
            sql.truncate(sql.len() - 5);
            sql.push_str(" = ");
            parameter(
                &mut sql,
                &mut args,
                sea_query::extension::postgres::PgFunc::any(array).into(),
            )?;
            continue;
        }
        let (value, tail) = literal(token)?;
        input = tail;
        if let Some(inner) = value.strip_prefix('{').and_then(|v| v.strip_suffix('}')) {
            let values = key_filter::uuid_values(inner)?;
            parameter(&mut sql, &mut args, Expr::val(values).cast_as("text[]"))?;
        } else if parse_uuid_bytes(&value).is_ok() {
            parameter(&mut sql, &mut args, Expr::val(value).cast_as("text"))?;
        } else if value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        {
            // Fixed enum labels and JSON keys must retain unknown-literal typing.
            parameter(&mut sql, &mut args, Expr::Constant(value.into()))?;
        } else {
            return Err(INVALID);
        }
    }
    sql.push(')');
    Ok(Expr::cust_with_exprs(sql, args))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invoice_repository::builder::statement;
    use sea_query::Query;
    const ID: &str = "12345678-0000-0000-0000-000000000001";
    fn rendered(s: &str) -> String {
        statement(Query::select().expr(predicate(s).unwrap())).0.0
    }
    #[test]
    fn large_key_sets_and_row_literals_are_single_bound_values() {
        let ids = vec![ID; 2048].join("','");
        for input in [
            format!("x.id = any(array['{ids}']::uuid[])"),
            format!("x.version_id in ('{ids}')"),
            format!("x.job_id=any('{{{ID}}}'::uuid[])"),
            format!("x.job_id='{ID}'::uuid"),
            r#"row(x.id,x.label)::text in ('(a,O''Brien)',E'(b,\\test;$1--)')"#.into(),
        ] {
            let sql = rendered(&input);
            assert!(!sql.contains(ID) && !sql.contains("Brien") && !sql.contains("test;"));
            assert!(sql.contains("$1") && !sql.contains("$2"));
        }
    }
    #[test]
    fn rejects_damaged_keys_and_statement_boundaries() {
        for value in [
            "x.id=any(array['bad']::uuid[])",
            "x.id='incomplete",
            "x.id=$1",
            "x.id=x.id;",
            "true--",
            "true/*",
            "x.id=any('{bad}'::uuid[])",
        ] {
            assert!(predicate(value).is_err());
        }
    }
}

#[cfg(test)]
mod key_test_dao;
