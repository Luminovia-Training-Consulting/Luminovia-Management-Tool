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
