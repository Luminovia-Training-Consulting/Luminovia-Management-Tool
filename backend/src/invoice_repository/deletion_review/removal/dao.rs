//! Permission checks for the exact nonempty relations in a reviewed scope.
//! Never cache privileges across the storage handoff or a transaction boundary.
use super::*;

pub(super) async fn access(
    db: &mut PgConnection,
    op: &Operation,
    catalog: &Catalog,
    scope: &Scope,
) -> Result<BTreeMap<String, String>> {
    let counts = &op.expected.as_ref().ok_or(CHANGED)?["counts"];
    let mut tables = BTreeSet::new();
    for (name, _) in &scope.0 {
        if counts[name].as_u64().ok_or(CHANGED)? > 0 {
            catalog.primary_key(name)?;
            tables.insert(name.as_str());
        }
    }
    if tables.is_empty() {
        return Ok(BTreeMap::new());
    }
    let names: Vec<_> = tables.into_iter().collect();
    let (sql, args) = crate::invoice_repository::builder::statement(&scope_query(&names));
    let rows = sqlx::query_as_with(sql, args).fetch_all(db).await?;
    approved_views(&names, rows)
}
fn scope_query(names: &[&str]) -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, extension::postgres::PgExpr};
    let fixed = |s: &'static str| Expr::Constant(s.into());
    let current = Expr::from(Func::cust("pg_catalog.current_user"));
    let relation = Expr::col(("t", "oid"));
    let view = Expr::col(("v", "oid"));
    let keys = Query::select()
        .expr_as(
            Func::cust("unnest").arg(
                Expr::val(names.iter().map(|n| n.to_string()).collect::<Vec<_>>())
                    .cast_as("text[]"),
            ),
            "name",
        )
        .take();
    let trigger = Query::select()
        .column("tgrelid")
        .from(("pg_catalog", "pg_trigger"))
        .and_where(Expr::col("tgrelid").eq(relation.clone()))
        .and_where(Expr::col("tgenabled").is_in(["O", "A"].map(fixed)))
        .and_where(
            Expr::col("tgfoid")
                .eq(fixed("private.guard_permanent_deletion()").cast_as("regprocedure")),
        )
        .take();
    let mut q = Query::select();
    q.column(("requested", "name"))
        .expr(relation.clone().cast_as("bigint"))
        .from_subquery(keys, "requested")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_class"),
            "t",
            relation
                .clone()
                .eq(Expr::col(("requested", "name")).cast_as("regclass")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_class"),
            "v",
            Expr::col(("v", "relname"))
                .eq(fixed("removal_").concatenate(relation.clone().cast_as("text")))
                .and(Expr::col(("v", "relnamespace")).eq(fixed("private").cast_as("regnamespace")))
                .and(Expr::col(("v", "relkind")).eq(fixed("v"))),
        );
    for privilege in ["DELETE", "SELECT"] {
        q.and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(current.clone())
                .arg(view.clone())
                .arg(privilege)
                .into(),
        );
    }
    q.and_where(Expr::exists(trigger))
        .and_where(
            relation
                .ne(fixed("public.documents").cast_as("regclass"))
                .or(Func::cust("pg_catalog.has_column_privilege")
                    .arg(current)
                    .arg(view)
                    .arg("current_version_id")
                    .arg("UPDATE")),
        )
        .take()
}

fn approved_views(names: &[&str], rows: Vec<(String, i64)>) -> Result<BTreeMap<String, String>> {
    if rows.len() != names.len() {
        return Err(DENIED);
    }
    let mut views = BTreeMap::new();
    for (name, oid) in rows {
        let oid = u32::try_from(oid).ok().filter(|v| *v != 0).ok_or(DENIED)?;
        if names.binary_search(&name.as_str()).is_err()
            || views
                .insert(name, format!("private.removal_{oid}"))
                .is_some()
        {
            return Err(DENIED);
        }
    }
    Ok(views)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_batch_requires_each_requested_relation_exactly_once() {
        let names = ["public.documents", "public.jobs"];
        let row = |i: usize, oid| (names[i].to_owned(), oid);
        let views = approved_views(&names, vec![row(1, 21), row(0, 20)]).unwrap();
        assert_eq!(views[names[0]], "private.removal_20");
        for bad in [
            vec![row(0, 20)],
            vec![row(1, 20), row(1, 21)],
            vec![row(0, 20), ("public.other".into(), 21)],
            vec![row(0, -1), row(1, 21)],
        ] {
            assert_eq!(approved_views(&names, bad), Err(DENIED));
        }
    }
}
