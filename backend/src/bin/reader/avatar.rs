//! Only use the native reservation decision for the exact submitted metadata.
//! Nested SQL and other writers retain the original metadata checks.
use super::business_activity::sql;
use luminovia_backend::invoice_repository::activity_fingerprint;
use std::io::{self, Write};

const LEGACY_INSERT_VERSION_SHA: &str =
    "c3a2fc644c4960dbdbe086513b4ae4b78c5510a878d081be49450174b6e8e5c2";

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let [create, edit, _, insert] = luminovia_backend::invoice_repository::reservation_signatures();
    let document_writes = [
        sql::CREATED_RESERVATION_WRITE_DOCUMENT,
        sql::REVIEWED_UPDATED_RESERVATION_WRITE_DOCUMENT,
        create,
        edit,
    ]
    .map(activity_fingerprint);
    let version_writes = [
        LEGACY_INSERT_VERSION_SHA.to_owned(),
        activity_fingerprint(insert),
    ];
    for (table, event, name, function, digest, fingerprints, identity) in [
        (
            "public.documents",
            "BEFORE INSERT OR UPDATE OF kind, scope, owner_id, uploaded_by, mime_type, size_bytes",
            "documents_avatar_metadata",
            "validate_avatar_document_metadata",
            "b4ed906eb5795064d2d9f2dd915746873ae6a2642f9159bb0d7c9b33f1410ff7",
            document_writes.as_slice(),
            "new.id::text=current_setting('luminovia.resv_document',true)
 and new.kind=current_setting('luminovia.resv_kind',true)
 and new.scope=current_setting('luminovia.resv_scope',true)
 and new.owner_id::text=current_setting('luminovia.resv_owner',true)
 and (new.kind<>'avatar' or new.uploaded_by=auth.uid() and new.owner_id=auth.uid())",
        ),
        (
            "public.document_versions",
            "BEFORE INSERT OR UPDATE OF document_id, mime_type, size_bytes",
            "versions_avatar_metadata",
            "validate_avatar_version_metadata",
            "f2e54d09f5f83ebd8e18519794fb9ddd019f52f6ecf425107c4999626411ee14",
            version_writes.as_slice(),
            "new.id::text=current_setting('luminovia.resv_version',true)
 and new.document_id::text=current_setting('luminovia.resv_document',true)
 and new.uploaded_by=auth.uid()",
        ),
    ] {
        let hashes = fingerprints
            .iter()
            .map(|pin| format!("'{pin}'"))
            .collect::<Vec<_>>()
            .join(",");
        let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
        let call = format!("EXECUTE FUNCTION private.{function}()");
        let seal = format!(
            "'Luminovia Rust {name} {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
        );
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.{function}()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{digest}'
 and (pg_get_triggerdef(t.oid)=$expected${shape} {call}$expected$
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when ((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and current_setting('request.method',true)='POST'
 and auth.uid() is not null and ({identity})
 and new.mime_type=current_setting('luminovia.resv_checked_mime',true)
 and new.size_bytes::text=current_setting('luminovia.resv_checked_size',true)
 and encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({hashes})) is not true)
 {call};
select format('comment on trigger {name} on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 \gexec"#
        )?;
    }
    Ok(())
}
