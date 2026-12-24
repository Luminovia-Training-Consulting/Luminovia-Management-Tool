//! Catalog::freeze uses the database's native composite-key encoding.
//! Do not split record values on commas or rewrite aliases inside them.
use super::super::catalog;
use super::{Result, list, uuid};
use sea_query::{Expr, ExprTrait, Func, extension::postgres::PgFunc};

pub(super) fn lower(mut body: &str) -> Result<Option<Expr>> {
    while let Some(inner) = body.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        body = inner;
    }
    if let Some((columns, tail)) = body
        .strip_prefix("row(")
        .and_then(|s| s.split_once(")::text in ("))
    {
        let mut keys = Vec::new();
        let mut source = None;
        for column in columns.split(',') {
            let Some((alias, name)) = field(column) else {
                return Ok(None);
            };
            if source.is_some_and(|a| a != alias) {
                return Ok(None);
            }
            source = Some(alias);
            keys.push(Expr::col((alias, name.to_owned())));
        }
        if !tail.starts_with("'(") && !tail.starts_with("E'(") {
            return Ok(None);
        }
        let (values, end) = list(tail)?;
        if end != ")" {
            return Ok(None);
        }
        let row = Expr::from(Func::cust("row").args(keys)).cast_as("text");
        return Ok(Some(
            row.eq(PgFunc::any(Expr::val(values).cast_as("text[]"))),
        ));
    }
    let Some((column, tail)) = body.split_once(" = any(array[") else {
        return Ok(None);
    };
    let Some((alias, name)) = field(column) else {
        return Ok(None);
    };
    let (keys, end) = list(tail)?;
    if end != "]::uuid[])" {
        return Ok(None);
    }
    let ids = keys.iter().map(|id| uuid(id)).collect::<Result<Vec<_>>>()?;
    Ok(Some(Expr::col((alias, name.to_owned())).eq(PgFunc::any(
        Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
    ))))
}

fn field(input: &str) -> Option<(&'static str, &str)> {
    let (alias, name) = input.split_once('.')?;
    let alias = match alias {
        "x" => "x",
        "y" => "y",
        _ => return None,
    };
    catalog::ident(name).ok()?;
    Some((alias, name))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_frozen_sets_are_lowered() {
        let id = "00000000-0000-4000-8000-000000000033";
        let array = format!("x.account_key = any(array['{id}']::uuid[])");
        let record = "row(x.code,x.revision)::text in ('(x.notes,1)')";
        for rule in [array.as_str(), record] {
            assert!(lower(&format!("(({rule}))")).unwrap().is_some());
            assert!(lower(&format!("{rule} or {rule}")).unwrap().is_none());
        }
        assert!(
            lower(&record.replace("x.code", "y.code"))
                .unwrap()
                .is_none()
        );
        assert!(lower(&array.replace(id, "broken")).is_err());
    }
}
