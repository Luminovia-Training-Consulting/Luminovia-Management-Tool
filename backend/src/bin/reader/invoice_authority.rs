//! Only the native writer can handle active lines after it validated all
//! claim terms in this serializable transaction. Preserve the original check
//! on other statements, earlier binaries, nested writes and other logins.
use super::business_activity::sql;
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let insert = sql::CREATED_SUBMISSION_WRITE_ITEMS;
    let typed_insert = luminovia_backend::invoice_repository::invoice_item_statement();
    let review = luminovia_backend::invoice_repository::invoice_review_statement();
    let shape = "CREATE TRIGGER invoice_item_active_claim BEFORE INSERT OR UPDATE OF active, claim_id, interim ON public.invoice_items FOR EACH ROW";
    let call = "EXECUTE FUNCTION private.invoice_item_requires_confirmed_claim()";
    let seal = format!(
        "'Luminovia Rust invoice authority {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
    );
    writeln!(
        out,
        r#"lock table public.invoice_items in share row exclusive mode;
select (case when exists(select from pg_trigger t
 where t.tgrelid='public.invoice_items'::regclass and t.tgname='invoice_item_active_claim'
 and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.invoice_item_requires_confirmed_claim()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='30be5163b6f1be99f08a6dfa6b1eaf1be5524d99a1a2b76cb8efc120a188d8b3'
 and (pg_get_triggerdef(t.oid)=$original${shape} {call}$original$
 or (starts_with(pg_get_triggerdef(t.oid),$prefix${shape} WHEN $prefix$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
CREATE OR REPLACE TRIGGER invoice_item_active_claim BEFORE INSERT OR UPDATE OF active, claim_id, interim ON public.invoice_items FOR EACH ROW
 when ((session_user='{login}'::name and current_user='authenticated'::name
 and auth.uid() is not null and current_setting('request.method',true)='POST'
 and current_setting('transaction_isolation')='serializable' and pg_trigger_depth()=0
 and new.active and new.invoice_id::text=current_setting('luminovia.authorised_invoice',true)
 and ((current_setting('request.path',true) in ('/rpc/submit_invoice','/rpc/submit_exception_invoice','/rpc/submit_invoice_series_entry')
       and (current_query() collate "C"=$submit${typed_insert}$submit$
            or encode(sha256(convert_to(current_query(),'UTF8')),'hex') collate "C"='{insert}'))
   or (current_setting('request.path',true)='/rpc/review_invoice'
       and new.invoice_id::text=current_setting('luminovia.review_invoice',true)
       and current_query() collate "C"=$review${review}$review$))) is not true)
 {call};
select format('comment on trigger invoice_item_active_claim on public.invoice_items is %L',{seal})
 from pg_trigger t where t.tgrelid='public.invoice_items'::regclass and t.tgname='invoice_item_active_claim'
\gexec"#
    )
}

#[test]
fn previous_submission_is_pinned_and_current_write_stays_exact() {
    let mut output = Vec::new();
    install(&mut output, "writer_login").unwrap();
    let rendered = String::from_utf8(output).unwrap();
    let prior = sql::CREATED_SUBMISSION_WRITE_ITEMS;
    let current = luminovia_backend::invoice_repository::invoice_item_statement();
    assert_eq!(prior.len(), 64);
    assert_eq!(rendered.matches(prior).count(), 1);
    assert!(rendered.contains(&format!(
        "encode(sha256(convert_to(current_query(),'UTF8')),'hex') collate \"C\"='{prior}'"
    )));
    assert!(rendered.contains(&format!(
        "current_query() collate \"C\"=$submit${current}$submit$"
    )));
}
