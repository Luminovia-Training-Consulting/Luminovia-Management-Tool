use super::*;
#[derive(Default, PartialEq, Eq)]
pub(super) struct Catalog {
    pub(super) refs: BTreeMap<String, Vec<Foreign>>,
    keys: BTreeMap<String, Vec<(String, bool)>>,
}
#[derive(PartialEq, Eq)]
pub(super) struct Foreign {
    pub(super) child: String,
    name: String,
    pub(super) cascade: bool,
    pub(super) columns: Vec<(String, String)>,
}
impl Foreign {
    // Caller must separately match the parent public.profiles.
    pub(super) fn chat_owner(&self) -> bool {
        self.child == "public.chat_rooms"
            && matches!(self.columns.as_slice(), [(local, remote)] if local=="owner_id" && remote=="id")
    }

    pub(super) fn join(&self, alias: &str) -> String {
        let capacity = self
            .columns
            .iter()
            .map(|(a, b)| a.len() + b.len() + alias.len() + 4)
            .sum::<usize>()
            + self.columns.len().saturating_sub(1) * 5;
        let mut out = String::with_capacity(capacity);
        for (index, (local, remote)) in self.columns.iter().enumerate() {
            if index > 0 {
                out.push_str(" and ");
            }
            out.push_str("x.");
            out.push_str(local);
            out.push('=');
            out.push_str(alias);
            out.push('.');
            out.push_str(remote);
        }
        out
    }
}
// Only ordinary unquoted names are supported. Unknown schemas and compound
// identifier syntax must stop review, never remove a dependency from it.
pub(super) fn ident(s: &str) -> Result<()> {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        Ok(())
    } else {
        Err(INVALID)
    }
}
pub(super) fn table(s: &str) -> Result<()> {
    let (ns, name) = s.split_once('.').ok_or(INVALID)?;
    if !matches!(ns, "private" | "public") {
        return Err(DENIED);
    }
    ident(name)
}
impl Catalog {
    pub(super) async fn load(db: &mut PgConnection) -> Result<Self> {
        let mut out = Self::default();
        let rows = catalog_dao::foreign(db).await?;
        for row in rows {
            let refs = out.refs.entry(row.try_get("parent")?).or_default();
            let child: String = row.try_get("child")?;
            let name: String = row.try_get("name")?;
            if refs
                .last()
                .is_none_or(|f| f.child != child || f.name != name)
            {
                refs.push(Foreign {
                    child,
                    name,
                    cascade: row.try_get("cascade_delete")?,
                    columns: vec![],
                })
            }
            let pair: (String, String) = (row.try_get("local_col")?, row.try_get("remote_col")?);
            ident(&pair.0)?;
            ident(&pair.1)?;
            refs.last_mut().ok_or(INVALID)?.columns.push(pair);
        }
        let keys = catalog_dao::primary(db).await?;
        for (t, k, u) in keys {
            ident(&k)?;
            out.keys.entry(t).or_default().push((k, u));
        }
        Ok(out)
    }
    /// Reuse the ordered, validated key columns read for this transaction.
    pub(super) fn key_columns(&self, name: &str) -> Result<&[(String, bool)]> {
        table(name)?;
        self.keys
            .get(name)
            .filter(|keys| !keys.is_empty())
            .map(Vec::as_slice)
            .ok_or(INVALID)
    }
    pub(super) fn primary_key(&self, name: &str) -> Result<String> {
        let columns = self.key_columns(name)?;
        Ok(columns
            .iter()
            .map(|(key, _)| format!("x.{key}"))
            .collect::<Vec<_>>()
            .join(","))
    }
    pub(super) fn references(&self, t: &str) -> impl Iterator<Item = &Foreign> {
        self.refs.get(t).into_iter().flatten()
    }
    pub(super) async fn freeze(&self, db: &mut PgConnection, s: &mut Scope) -> Result<()> {
        s.merge();
        let mut out = Scope::default();
        let mut pending = s.0.drain(..).peekable();
        while let Some((table_name, predicate)) = pending.next() {
            table(&table_name)?;
            let keys = self.keys.get(&table_name).ok_or(INVALID)?;
            if let [(column, true)] = keys.as_slice() {
                // Keep one statement snapshot for adjacent UUID relations.
                // Each branch retains its own overflow sentinel. Composite
                // keys use PostgreSQL's native record spelling below.
                let mut size = predicate.len();
                let mut batch = vec![(table_name, predicate, column)];
                while batch.len() < 8 {
                    let Some((name, filter)) = pending.peek() else {
                        break;
                    };
                    table(name)?;
                    let [(key, true)] = self.keys.get(name).ok_or(INVALID)?.as_slice() else {
                        break;
                    };
                    if size.saturating_add(filter.len()) > 128 * 1024 {
                        break;
                    }
                    size += filter.len();
                    let (name, filter) = pending.next().ok_or(INVALID)?;
                    batch.push((name, filter, key));
                }
                freeze_uuid(db, batch, &mut out).await?;
            } else {
                let cols = keys
                    .iter()
                    .map(|(name, _)| format!("x.{name}"))
                    .collect::<Vec<_>>()
                    .join(",");
                let expr = format!("row({cols})::text");
                let ids =
                    selection_dao::record_keys(db, self, &table_name, &predicate, true).await?;
                let selection = (!ids.is_empty()).then(|| format!("{expr} in ({})", ids.join(",")));
                frozen(&mut out, table_name, predicate, selection);
            }
        }
        drop(pending);
        *s = out;
        Ok(())
    }
}

async fn freeze_uuid(
    db: &mut PgConnection,
    batch: Vec<(String, String, &String)>,
    out: &mut Scope,
) -> Result<()> {
    let mut ids = vec![Vec::<String>::new(); batch.len()];
    let mut rows = selection_dao::frozen(db, &batch)?;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let group = ids
            .get_mut(row.try_get::<i32, _>(0)? as usize)
            .ok_or(INVALID)?;
        if group.len() >= LIMIT {
            return Err(ReadError::TooLarge);
        }
        // Validate every character before using the canonical UUID as a literal.
        group.push(uuid(row.try_get(1)?)?);
    }
    for ((name, predicate, column), mut keys) in batch.into_iter().zip(ids) {
        let selection = (!keys.is_empty()).then(|| {
            // Canonical lowercase UUID text and PostgreSQL UUIDs have the
            // same byte order. Keep prior plan snapshots reproducible.
            keys.sort_unstable();
            format!("x.{column} = any(array['{}']::uuid[])", keys.join("','"))
        });
        frozen(out, name, predicate, selection);
    }
    Ok(())
}

fn frozen(out: &mut Scope, t: String, p: String, selection: Option<String>) {
    let notices = matches!(
        t.as_str(),
        "public.notifications"
            | "private.notification_email_outbox"
            | "private.notification_push_outbox"
            | "private.customer_order_receipts"
    );
    match selection {
        Some(selected) if notices => out.add(&t, format!("({p}) or ({selected})")),
        Some(selected) => out.add(&t, selected),
        None if notices => out.add(&t, p),
        None => {}
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    #[test]
    fn template_removal_only_owns_direct_topic_links_and_planning_budget() {
        let id = "00000000-0000-4000-8000-000000000033";
        let other = "00000000-0000-4000-8000-000000000044";
        let mut catalog = Catalog::default();
        let mut refs = vec![];
        let children = [
            "public.course_template_topics",
            "private.course_template_planning_budgets",
        ];
        let retained = [
            "public.course_runs",
            "public.jobs",
            "public.documents",
            "public.document_versions",
            "private.resource_comments",
            "private.wiki_revision_course_templates",
            "public.building_blocks",
            "public.topics",
        ];
        for child in children.into_iter().chain(retained) {
            refs.push(Foreign {
                child: child.into(),
                name: "template_fk".into(),
                cascade: true,
                columns: vec![("template_id".into(), "id".into())],
            });
        }
        catalog.refs.insert("public.course_templates".into(), refs);
        let scope = Scope::base(&catalog, "course_template", id).unwrap();
        let entries = scope
            .0
            .iter()
            .map(|(t, p)| (t.as_str(), p.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(entries.len(), 3);
        assert!(scope::template_scope(id, entries.iter().copied()).is_ok());
        assert!(scope::template_scope(id, entries[..1].iter().copied()).is_ok());
        assert!(scope::template_scope(other, entries.iter().copied()).is_err());
        for table in retained {
            assert!(scope.selector(table).is_none());
            assert!(
                scope::template_scope(id, entries.iter().copied().chain([(table, entries[1].1)]))
                    .is_err()
            );
        }
        assert!(scope::template_scope(id, entries.iter().copied().chain([entries[1]])).is_err());
        catalog.refs.get_mut("public.course_templates").unwrap()[0].columns[0].0 =
            "topic_id".into();
        let wrong = Scope::base(&catalog, "course_template", id).unwrap();
        assert!(
            scope::template_scope(id, wrong.0.iter().map(|(t, p)| (t.as_str(), p.as_str())))
                .is_err()
        );
    }

    #[test]
    fn primary_key_preserves_constraint_order_and_requires_known_table() {
        let mut c = Catalog::default();
        c.keys.insert(
            "public.notes".into(),
            vec![("tenant_id".into(), true), ("entry_id".into(), false)],
        );
        assert_eq!(
            c.primary_key("public.notes").unwrap(),
            "x.tenant_id,x.entry_id"
        );
        assert!(c.primary_key("public.unknown").is_err());
        assert!(c.primary_key("auth.users").is_err());
        assert!(c.primary_key("public.notes;").is_err());
    }
}

#[cfg(test)]
mod reference_test_dao;
