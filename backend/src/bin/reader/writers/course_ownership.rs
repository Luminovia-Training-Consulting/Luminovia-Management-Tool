//! Verify the original hooks and helpers before handing exact native writes
//! to Rust. Direct SQL, nested writes and unrelated RPCs retain every guard.
use super::job_effects::Effect;
use crate::activity_wire as sql;
use sha2::{Digest, Sha256};
use std::io::{self, Write};

const ROOM: Effect = Effect::new(
    "public.chat_rooms",
    "BEFORE INSERT",
    "course_chat_owner",
    "assign_course_chat_owner",
    "7b2a59711fcbdd9e21ebaaea083e2c94e92d38d0529510feccfd3c7071d63632",
    r#"new.kind='lecturer_course' and new.owner_id=auth.uid()
       and new.job_id::text=current_setting('luminovia.offer_id',true)
       and current_query()=$stmt$insert into private.course_room_insert(job_id,owner_id) values($1::text::uuid,$2::text::uuid) returning id::text$stmt$"#,
);

const CHECKED: &str = r#"current_setting('luminovia.course_share_checked',true)='rust-v1'
 and current_setting('request.method',true)='POST' and new.removed_at is null
 and new.run_id::text=current_setting('luminovia.course_share_run',true)
 and new.version_id::text=current_setting('luminovia.course_share_version',true)"#;

const EFFECTS: &[Effect] = &[
    ROOM,
    Effect::new(
        "private.course_resources",
        "BEFORE INSERT OR UPDATE OF version_id, removed_at",
        "guard_course_dedicated_document",
        "guard_course_dedicated_document",
        "aac25f91dcd11bfd5582a7f64e3f3d8e66943ef2a075a71ed7b82e764b5cca34",
        CHECKED,
    ),
    Effect::new(
        "private.course_resources",
        "BEFORE INSERT OR UPDATE OF version_id",
        "support_course_resource_guard",
        "support_course_resource_guard",
        "e5f47ac2888158d6d423da9ace7be6cefec44a9ba3c2155a0d42501c95b62f0e",
        CHECKED,
    ),
];

/// Pin the full activity statement, including its receipt and audit CTE.
/// A withdrawal never needs a valid source and keeps the legacy exception.
pub(super) fn command(predicate: &str) -> String {
    let digest =
        |query: &str| luminovia_backend::hex::encode_lower(&Sha256::digest(query.as_bytes()));
    let key = "encode(sha256(convert_to(current_query(),'UTF8')),'hex')";
    let share = digest(sql::SHARE);
    let typed_share = digest(luminovia_backend::invoice_repository::workspace_share_signature());
    let publish = digest(sql::PUBLISH);
    let typed_publish = digest(luminovia_backend::invoice_repository::material_statements()[0]);
    let [typed_file, typed_plan, typed_import] =
        luminovia_backend::invoice_repository::course_state_statements("course_resources")
    else {
        unreachable!("fixed file and plan writers")
    };
    let (typed_file, typed_plan) = (digest(typed_file), digest(typed_plan));
    let file = digest(sql::FILE);
    let plan = digest(sql::PLAN);
    let import = digest(sql::IMPORT_FILE);
    let typed_import = digest(typed_import);
    format!(
        r#"({predicate}) and (
        (current_setting('request.path',true)='/rpc/course_workspace_action' and
         ({key} in ('{share}','{typed_share}') or current_query()=$ws$update private.ws_lock_resource set category=$1,removed_at=null where id=$2::text::uuid returning id$ws$))
        or (current_setting('request.path',true) in ('/rpc/reuse_course_material','/rpc/academy_course_material_action') and
         ({key} in ('{publish}','{typed_publish}') or current_query()=$pub$update private.material_publish_shares set category=$1,removed_at=null returning id::text$pub$))
        or (current_setting('request.path',true)='/rpc/attach_course_session_evidence' and
         ({key} in ('{file}','{typed_file}') or current_query()=$file$update private.filing_resources set removed_at=null where id=$1::text::uuid$file$))
        or (current_setting('request.path',true)='/rpc/platform_json_plan' and {key} in ('{plan}','{typed_plan}'))
        or (current_setting('request.path',true) in ('/rpc/import_course_json','/rpc/import_course_json_batch_item') and {key} in ('{import}','{typed_import}')))"#
    )
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (signature, digest) in [
        (
            "chat_staff(uuid)",
            "e72302ee6676b12cc7bc0eed52411be507326f5a24d4d9de5a1caaed08ef8dfe",
        ),
        (
            "course_document_is_dedicated(uuid)",
            "20684954ee212fa0e0b0da894fce6a9e4e45ffb39279240e31f39da56dce2329",
        ),
        (
            "course_document_in_original_registry(uuid)",
            "8e500ba6a216f7afbbd4a72c1e0891de02a5cb1d980b42084a7933008576e112",
        ),
        (
            "company_invoice_intake_held_pdf(uuid)",
            "ea0bdd4e69fcd7d0daf334fcfffdd840edbbe0f51ef83b2e8f1c038ed73065e6",
        ),
    ] {
        writeln!(
            out,
            "select (case when encode(sha256(convert_to(pg_get_functiondef('private.{signature}'::regprocedure),'UTF8')),'hex')='{digest}' then '{login}' else '' end)::regrole;"
        )?;
    }
    ownership(out, login)?;
    sources(out, login)?;
    super::job_effects::guard(out, login, EFFECTS)
}

/// Native commands assign the owner only on insert. There is deliberately no
/// UPDATE OF ownership_kind or created_by in any native statement. Verify
/// the column grants and leave the physical integrity trigger fully enabled.
fn ownership(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"
select (case when exists(select from pg_trigger t
 where t.tgrelid='private.course_resources'::regclass and t.tgname='keep_course_resource_owner'
 and not t.tgisinternal and t.tgenabled='O'
 and pg_get_triggerdef(t.oid)=$orig$CREATE TRIGGER keep_course_resource_owner BEFORE UPDATE OF ownership_kind, created_by ON private.course_resources FOR EACH ROW EXECUTE FUNCTION private.keep_course_resource_owner()$orig$
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='c24bd5bfa3699c8d46bb0445c71ffc62f9b7e140e7c6abffedd397f46b47e997')
 and not exists(select from pg_attribute a where a.attrelid in
 ('private.course_resources'::regclass,'private.ws_lock_resource'::regclass,
  'private.material_publish_shares'::regclass,'private.material_publish_withdraw'::regclass,
  'private.import_resources'::regclass,'private.plan_cat_resources'::regclass,'private.filing_resources'::regclass)
 and a.attname in ('ownership_kind','created_by') and not a.attisdropped
 and (has_column_privilege('authenticated',a.attrelid,a.attnum,'UPDATE')
 or has_column_privilege('{login}',a.attrelid,a.attnum,'UPDATE')))
 then '{login}' else '' end)::regrole;

create or replace view private.course_room_creator with(security_barrier=true) as
 select a.actor,a.offer,p.active,array(select r.role::text from public.user_roles r where r.user_id=a.actor) roles,
  exists(select from private.reader_installation i
   where i.edition='internal' and i.enabled
   and (j.course_run_id is null or exists(
    select from public.course_runs run
    join private.company_premium_settings s on s.organisation_id=run.organisation_id
    where run.id=j.course_run_id and s.enabled and s.activation))) as lms_enabled
 from private.allocation_scope a join public.profiles p on p.id=a.actor
 join public.jobs j on j.id=a.offer
 where session_user='{login}'::name and current_user='authenticated'::name
 and a.actor=auth.uid() and current_setting('request.method',true)='POST';
create or replace view private.course_room_insert with(security_barrier=true) as
 select id,job_id,owner_id from public.chat_rooms r where r.kind='lecturer_course'
 and exists(select from private.course_room_creator c where c.offer=r.job_id and c.lms_enabled and
 r.owner_id is not distinct from (case when c.active and
 c.roles && array['admin','owner','management','senior_lecturer','lecturer'] then c.actor end))
 with local check option;
revoke all on private.course_room_creator,private.course_room_insert from public,anon,authenticated,service_role;
grant select on private.course_room_creator to authenticated;
grant select(id),insert(job_id,owner_id) on private.course_room_insert to authenticated;"#
    )
}

#[test]
fn new_lecturer_rooms_require_platform_and_linked_course_lms() {
    let mut output = Vec::new();
    ownership(&mut output, "allocation_fixture").unwrap();
    let sql = String::from_utf8(output).unwrap();
    let (creator, insert) = sql
        .split_once("create or replace view private.course_room_insert")
        .unwrap();
    assert!(creator.contains("i.edition='internal' and i.enabled"));
    assert!(creator.contains("j.course_run_id is null or exists("));
    assert!(creator.contains("s.organisation_id=run.organisation_id"));
    assert!(creator.contains("run.id=j.course_run_id and s.enabled and s.activation"));
    assert!(insert.contains("c.offer=r.job_id and c.lms_enabled and"));
    assert!(insert.contains("with local check option"));
}

/// Reuse the existing internal document projection so every share excludes
/// support evidence, optional website attachments, retained commercial files,
/// pending intake and edition-specific exam/attendance documents. Expose
/// just the eligible run/version pair behind the original command scopes.
fn sources(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"
create or replace view private.course_share_source with(security_barrier=true) as
 with target as materialized (
  select nullif(current_setting('luminovia.course_share_run',true),'')::uuid run_id,
   nullif(current_setting('luminovia.course_share_version',true),'')::uuid version_id,
   current_setting('request.path',true) route
  where session_user='{login}'::name and current_user='authenticated'::name
   and current_setting('request.method',true)='POST' and auth.jwt()->>'role'='authenticated'
 )
 select t.run_id,t.version_id from target t join public.document_versions v on v.id=t.version_id
 join private.learning_file_documents d on d.id=v.document_id
 where case
 when t.route='/rpc/course_workspace_action' then
  exists(select from private.ws_writer w where w.id=t.run_id and w.operation='resource_share')
  and exists(select from private.ws_share_source s where s.id=t.version_id and s.document_id=d.id)
 when t.route in ('/rpc/reuse_course_material','/rpc/academy_course_material_action') then
  t.run_id::text=current_setting('luminovia.material_run',true)
  and exists(select from private.learning_file_writer w where w.id=t.run_id)
  and exists(select from private.learning_file_version f where f.id=t.version_id and f.document_id=d.id)
 when t.route='/rpc/attach_course_session_evidence' then
  exists(select from private.filing_evidence e where e.internal and e.run_id=t.run_id
   and e.version_id=t.version_id and e.document_id=d.id)
 when t.route='/rpc/platform_json_plan' then
  exists(select from private.plan_cat_runs r where r.id=t.run_id)
  and exists(select from private.plan_cat_versions f where f.id=t.version_id and f.document_id=d.id)
 when t.route in ('/rpc/import_course_json','/rpc/import_course_json_batch_item') then
  exists(select from private.import_runs r where r.id=t.run_id)
  and exists(select from private.import_versions f where f.id=t.version_id and f.document_id=d.id)
 else false end
 -- The importer locks the documents in stable order before this read.
 -- Lock the version here without granting it UPDATE on a new column.
 for share of v;
revoke all on private.course_share_source from public,anon,authenticated,service_role;
grant select on private.course_share_source to authenticated;"#
    )
}
