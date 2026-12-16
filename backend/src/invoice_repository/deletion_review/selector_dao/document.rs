//! Version ownership must be resolved through the document. An avatar,
//! submission or resource can point to an older version of the same file.
use super::super::{Result, uuid};
use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Query};

const AVATAR: &str =
    "document_version_id in(select id from public.document_versions where document_id='";
const SCOPED: &str =
    " in (select scoped.id from public.document_versions scoped where (scoped.document_id='";

pub(in crate::invoice_repository::deletion_review) fn avatar(id: &str) -> String {
    format!("x.{AVATAR}{id}'::uuid)")
}

pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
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
