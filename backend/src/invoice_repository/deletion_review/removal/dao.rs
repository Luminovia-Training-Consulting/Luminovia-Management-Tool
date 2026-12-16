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
    let rows = sqlx::query_as::<_, (String,i64)>(
        "select requested.name, t.oid::bigint
         from unnest($1::text[]) as requested(name)
         join pg_catalog.pg_class t on t.oid=requested.name::regclass
         join pg_catalog.pg_class v on v.relname='removal_'||t.oid::text
          and v.relnamespace='private'::regnamespace and v.relkind='v'
         where has_table_privilege(current_user,v.oid,'DELETE')
           and has_table_privilege(current_user,v.oid,'SELECT')
           and exists(select from pg_catalog.pg_trigger g where g.tgrelid=t.oid and g.tgenabled in ('O','A')
               and g.tgfoid='private.guard_permanent_deletion()'::regprocedure)
           and (t.oid<>'public.documents'::regclass or has_column_privilege(current_user,v.oid,'current_version_id','UPDATE'))"
    ).bind(&names).fetch_all(db).await?;
    approved_views(&names, rows)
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
