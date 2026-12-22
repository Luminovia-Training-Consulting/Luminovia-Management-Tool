//! Offline writer setup. Install after the claims and integration projections.
//! Never grant a receivables writer access to key material or destinations.
use std::io::{self, Write};
mod hooks {
    //! Exact private function definitions on the supported DB release, obtained
    //! under search_path=pg_catalog. An unknown function or trigger aborts setup.
    use super::SOURCES;
    use std::io::{self, Write};
    const FUNCTIONS: &[(&str, &str)] = &[
        (
            "enqueue_company_accounting_webhook()",
            "55d980f1fb2a21f8e16bed62ecb3e57c4e9a6f88f1392cd608e5dd62c9154362",
        ),
        (
            "company_accounting_webhook_issuer(uuid)",
            "a7aae0fbc05d55ceb305669121a90afd487b8e49daa3a1775169d74a0e9628fd",
        ),
        (
            "course_index_integration_issuer(uuid)",
            "198f7c7f2be1fd0c60ea908f63e2e1ab7ae2c5f3fc9c3352c24b36059668016c",
        ),
        (
            "company_course_webhook_has_scope(private.company_integration_keys,private.company_course_webhooks)",
            "62f637c12b2ecf3c3b25066816f2c5f71495ea4a084f8697c1a247687972698c",
        ),
    ];

    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        for (signature, digest) in FUNCTIONS {
            writeln!(
                out,
                "select (case when encode(sha256(convert_to(pg_get_functiondef('private.{signature}'::regprocedure),'UTF8')),'hex')='{digest}' then '{login}' else '' end)::regrole;"
            )?;
        }
        for source in SOURCES {
            let table = source.table;
            let name = format!("company_accounting_webhook_{}", source.name);
            let shape = format!("CREATE TRIGGER {name} AFTER INSERT ON {table} FOR EACH ROW");
            let call = "EXECUTE FUNCTION private.enqueue_company_accounting_webhook()";
            let seal = format!(
                "'Luminovia Rust {name} {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
            );
            let route = source.route;
            let alternate = source.alternate;
            let kind = source.record;
            let scope = if let Some(reverse) = source.reverse {
                format!(
                    "new.invoice_id::text=current_setting('luminovia.bill_key',true)
 and ((current_setting('request.path',true)='{route}' and new.reverses_id is null
 and current_setting('luminovia.commerce_event',true)='{kind}')
 or (current_setting('request.path',true)='{alternate}' and new.reverses_id is not null
 and current_setting('luminovia.commerce_event',true)='{reverse}'))"
                )
            } else {
                format!(
                    "new.document_version_id::text=current_setting('luminovia.bill_version',true)
 and current_setting('request.path',true) in ('{route}','{alternate}')
 and current_setting('luminovia.commerce_event',true)='{kind}'"
                )
            };
            writeln!(
                out,
                r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.enqueue_company_accounting_webhook()'::regprocedure
 and (pg_get_triggerdef(t.oid)=$expected${shape} {call}$expected$
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} after insert on {table} for each row when ((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and (current_query()=$command${}$command$ or encode(sha256(convert_to(current_query(),'UTF8')),'hex')='{}')
 and current_setting('luminovia.commerce_query',true)=current_query()
 and nullif(current_setting('luminovia.commerce_batch',true),'') is not null
 and ({scope})) is not true)
 {call};
select format('comment on trigger {name} on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 \gexec"#,
                super::current(source),
                super::previous(source)
            )?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn replaces_each_verified_legacy_trigger() {
            let mut sql = Vec::new();
            super::install(&mut sql, "luminovia_command").unwrap();
            let sql = String::from_utf8(sql).unwrap();
            for source in super::SOURCES {
                let name = format!("company_accounting_webhook_{}", source.name);
                let guard = sql.find(&format!("and t.tgname='{name}'")).unwrap();
                let replace = sql
                    .find(&format!(
                        "create or replace trigger {name} after insert on {}",
                        source.table
                    ))
                    .unwrap();
                assert!(guard < replace);
            }
        }
    }
}
#[path = "../../commerce_source.rs"]
mod source;

const SOURCES: &[source::Source] = &[
    source::INVOICE,
    source::PAYMENT,
    source::CREDIT,
    source::REFUND,
];

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    hooks::install(out, login)?;
    // The actor projection includes the internal installation and role checks.
    // Bind the delivery to exactly the actor's fresh ledger row.
    writeln!(
        out,
        r#"create or replace view private.commerce_entry with (security_barrier=true) as
 with a as (select r.*,current_setting('luminovia.commerce_event',true) kind,
 nullif(current_setting('luminovia.commerce_entry',true),'')::uuid entry
 from private.receivable_actor r where session_user='{login}'::name)
 "#
    )?;
    for (i, s) in SOURCES.iter().enumerate() {
        if i > 0 {
            writeln!(out, "union all")?;
        }
        let source = if let Some(reverse) = s.reverse {
            format!("{} x join a on a.entry=x.id join private.accounting_customer_invoices i on i.id=x.invoice_id
 where x.recorded_by=a.id and x.invoice_id=a.key and a.gross and
 ((a.route='{}' and a.kind='{}' and x.reverses_id is null)
 or (a.route='{}' and a.kind='{reverse}' and x.reverses_id is not null))",s.table,s.route,s.record,s.alternate)
        } else {
            format!("{} x join a on a.entry=x.id join private.accounting_customer_invoices i on i.id=x.id
 where x.registered_by=a.id and x.document_version_id=a.version_key
 and a.route in ('{}','{}') and a.kind='{}'",s.table,s.route,s.alternate,s.record)
        };
        writeln!(
            out,
            "select i.id invoice_id,i.organisation_id,a.kind event_type from {source}
 and x.xmin=pg_current_xact_id_if_assigned()::xid
 and (current_setting('luminovia.commerce_query',true)=$statement${}$statement$ or encode(sha256(convert_to(current_setting('luminovia.commerce_query',true),'UTF8')),'hex')='{}')",
            current(s),previous(s)
        )?;
    }
    writeln!(
        out,
        r#";
create or replace view private.commerce_eligible with (security_barrier=true) as
 select s.id subscription_id,e.invoice_id,e.event_type
 from private.commerce_entry e
 join public.organisations o on o.id=e.organisation_id and o.archived_at is null
 join private.company_integration_keys k on k.organisation_id=o.id
 join private.company_course_webhooks s on s.integration_id=k.id and s.integration_version=k.version
 join private.integration_authorities issuer on issuer.id=k.issued_by and issuer.internal_admin
 join private.integration_authorities accountant on accountant.id=s.accounting_issuer and accountant.internal_admin and accountant.gross
 where k.revoked_at is null and k.expires_at>statement_timestamp() and k.purpose='course-index'
 and s.revoked_at is null;
create or replace view private.commerce_deliveries with (security_barrier=true) as
 select event_id,subscription_id,invoice_id,event_type from private.company_course_webhook_deliveries
 where session_user='{login}'::name
 and event_id=nullif(current_setting('luminovia.commerce_batch',true),'')::uuid
 and (subscription_id,invoice_id,event_type) in(select subscription_id,invoice_id,event_type from private.commerce_eligible)
 with local check option;
revoke all on private.commerce_entry,private.commerce_eligible,private.commerce_deliveries from public,anon,service_role,authenticated;
grant select(invoice_id,event_type) on private.commerce_entry to authenticated;
grant select(subscription_id) on private.commerce_eligible to authenticated;
grant insert(event_id,subscription_id,invoice_id,event_type) on private.commerce_deliveries to authenticated;"#
    )
}

// Retain only the prior writer's digest for rolling upgrades.
fn previous(s: &source::Source) -> &'static str {
    match s.name {
        "invoice" => "2fe5c333ec8104815e37982792e97558ee6b66b145a253e62eecac5cdb8d5fc7",
        "credit" => "b35f69975179878420317d17e79fed933fbf982dcb4a9785946c07b467422d28",
        "payment" => "89dc3d8f558bcca865098be75c2ce8ab68c53530b17bdb1b172977ee6d280d27",
        "refund" => "43491609c5731bacf0597d9e027b5047481c033248f99c20f37fb07f6ae025fa",
        _ => unreachable!("fixed accounting producer"),
    }
}
fn current(s: &source::Source) -> &'static str {
    let Some(sig) = luminovia_backend::invoice_repository::commerce_signature(s.name) else {
        unreachable!("fixed accounting producer");
    };
    sig
}
#[test]
fn both_ledger_and_hook_accept_the_exact_previous_and_current_writer() {
    let mut output = Vec::new();
    install(&mut output, "writer").unwrap();
    let sql = String::from_utf8(output).unwrap();
    for source in SOURCES {
        assert_eq!(sql.matches(current(source)).count(), 2);
        assert_eq!(sql.matches(previous(source)).count(), 2);
    }
}
