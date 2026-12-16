//! Version ownership must be resolved through the document. An avatar,
//! submission or resource can point to an older version of the same file.
use super::super::{Result, uuid};
use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Query, extension::postgres::PgFunc};

const AVATAR: &str =
    "document_version_id in(select id from public.document_versions where document_id='";
const SCOPED: &str =
    " in (select scoped.id from public.document_versions scoped where (scoped.document_id='";

pub(in crate::invoice_repository::deletion_review) fn avatar(id: &str) -> String {
    format!("x.{AVATAR}{id}'::uuid)")
}

const VERSIONS: &str = "x.version_id in (";

pub(in crate::invoice_repository::deletion_review) fn submissions(versions: &[String]) -> String {
    format!("{VERSIONS}'{}')", versions.join("','"))
}

// Multiple selected documents can contribute submission versions. Keep
// their fingerprint order, while sending one typed array to the server.
fn submission_keys(input: &str) -> Result<Option<Expr>> {
    let mut keys = Vec::new();
    let mut depth = 0usize;
    for arm in input.split(" or ") {
        let body = arm.trim_start_matches('(');
        depth += arm.len() - body.len();
        let Some(values) = body.strip_prefix(VERSIONS).filter(|v| v.starts_with("'")) else {
            return Ok(None);
        };
        let (values, tail) = super::list(values)?;
        let Some(close) = tail.strip_prefix(')') else {
            return Ok(None);
        };
        if !close.bytes().all(|c| c == b')') || close.len() > depth {
            return Ok(None);
        }
        depth -= close.len();
        for value in values {
            keys.push(uuid(&value)?);
        }
    }
    if depth != 0 {
        return Ok(None);
    }
    Ok(Some(Expr::col(("x", "version_id")).eq(PgFunc::any(
        Expr::val(keys).cast_as("text[]").cast_as("uuid[]"),
    ))))
}

pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
    if input.trim_start_matches('(').starts_with(VERSIONS) {
        return submission_keys(input);
    }
    let Some((alias, body)) = super::outer_column(input) else {
        return Ok(None);
    };
    let (column, value) = if let Some(value) = body
        .strip_prefix(AVATAR)
        .and_then(|s| s.strip_suffix("'::uuid)"))
    {
        ("document_version_id", value)
    } else {
        let Some((column, value)) = body.split_once(SCOPED) else {
            return Ok(None);
        };
        let column = match column {
            "submitted_version_id" => "submitted_version_id",
            "file_version_id" => "file_version_id",
            _ => return Ok(None),
        };
        let Some(value) = value.strip_suffix("'::uuid))") else {
            return Ok(None);
        };
        (column, value)
    };
    if value.len() != 36 {
        return Ok(None);
    }
    let versions = Query::select()
        .column("id")
        .from(("public", "document_versions"))
        .and_where(Expr::col("document_id").eq(builder::uuid(&uuid(value)?)))
        .take();
    Ok(Some(Expr::col((alias, column)).in_subquery(versions)))
}
