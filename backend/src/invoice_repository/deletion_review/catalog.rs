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
    columns: Vec<(String, String)>,
}
impl Foreign {
    // Caller must separately match the parent public.profiles.
    pub(super) fn chat_owner(&self) -> bool {
        self.child == "public.chat_rooms"
            && matches!(self.columns.as_slice(), [(local, remote)] if local=="owner_id" && remote=="id")
    }

    pub(super) fn join(&self, alias: &str) -> String {
        self.columns
            .iter()
            .map(|(a, b)| format!("x.{a}={alias}.{b}"))
            .collect::<Vec<_>>()
            .join(" and ")
    }
}
// Only ordinary unquoted names are supported. Unknown schemas and compound
// identifier syntax must stop review, never remove a dependency from it.
fn ident(s: &str) -> Result<()> {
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
        let rows=checked(sqlx::query("select c.confrelid::regclass::text parent,c.conrelid::regclass::text child,c.conname::text name,
 c.confdeltype='c' cascade_delete,a.attname::text local_col,b.attname::text remote_col
 from pg_catalog.pg_constraint c cross join lateral unnest(c.conkey,c.confkey) with ordinality k(a,b,n)
 join pg_catalog.pg_attribute a on a.attrelid=c.conrelid and a.attnum=k.a
 join pg_catalog.pg_attribute b on b.attrelid=c.confrelid and b.attnum=k.b
 where c.contype='f' and c.confrelid in(select oid from pg_catalog.pg_class where relnamespace in ('public'::regnamespace,'private'::regnamespace))
 and not(c.conrelid='public.audit_events'::regclass and c.conname='audit_events_actor_id_fkey')
 order by c.confrelid,c.conrelid,c.conname,k.n limit 50001").fetch_all(&mut *db).await?)?;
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
        let keys=checked(sqlx::query_as::<_,(String,String,bool)>("select c.conrelid::regclass::text,a.attname::text,a.atttypid='uuid'::regtype
 from pg_catalog.pg_constraint c cross join lateral unnest(c.conkey) with ordinality k(att,n)
 join pg_catalog.pg_attribute a on a.attrelid=c.conrelid and a.attnum=k.att
 where c.contype='p' and c.connamespace in ('public'::regnamespace,'private'::regnamespace) order by c.conrelid,k.n limit 50001").fetch_all(db).await?)?;
        for (t, k, u) in keys {
            ident(&k)?;
            out.keys.entry(t).or_default().push((k, u));
        }
        Ok(out)
    }
    pub(super) fn references(&self, t: &str) -> impl Iterator<Item = &Foreign> {
        self.refs.get(t).into_iter().flatten()
    }
    pub(super) async fn freeze(&self, db: &mut PgConnection, s: &mut Scope) -> Result<()> {
        s.merge();
        let mut out = Scope::default();
        for (t, p) in s.0.drain(..) {
            table(&t)?;
            let keys = self.keys.get(&t).ok_or(INVALID)?;
            let cols = keys
                .iter()
                .map(|k| format!("x.{}", k.0))
                .collect::<Vec<_>>()
                .join(",");
            let single = keys.len() == 1 && keys[0].1;
            let expr = if single {
                cols
            } else {
                format!("row({cols})::text")
            };
            let sql = format!(
                "select quote_literal(({expr})::text) from {t} x where {p} order by {expr} limit 50001"
            );
            let ids = checked(
                sqlx::query_scalar::<_, String>(AssertSqlSafe(sql))
                    .persistent(false)
                    .fetch_all(&mut *db)
                    .await?,
            )?;
            let notices = matches!(
                t.as_str(),
                "public.notifications"
                    | "private.notification_email_outbox"
                    | "private.notification_push_outbox"
                    | "private.customer_order_receipts"
            );
            if ids.is_empty() {
                if notices {
                    out.add(&t, p)
                }
                continue;
            }
            let ids = ids.join(",");
            let selected = if single {
                format!("{expr} = any(array[{ids}]::uuid[])")
            } else {
                format!("{expr} in ({ids})")
            };
            out.add(
                &t,
                if notices {
                    format!("({p}) or ({selected})")
                } else {
                    selected
                },
            )
        }
        *s = out;
        Ok(())
    }
}
