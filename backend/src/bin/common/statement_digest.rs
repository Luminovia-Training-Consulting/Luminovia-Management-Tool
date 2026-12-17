//! Pinned UTF-8 digests for the reader and maintenance installers.
use sea_query::{Expr, Func};
pub(crate) fn signature_hash(source: Expr) -> Expr {
    Expr::from(
        Func::cust("pg_catalog.encode")
            .arg(
                Func::cust("pg_catalog.sha256")
                    .arg(Func::cust("pg_catalog.convert_to").arg(source).arg("UTF8")),
            )
            .arg("hex"),
    )
}
