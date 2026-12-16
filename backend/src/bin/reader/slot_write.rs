use luminovia_backend::invoice_repository::slot_write::{self, BUSY, LOCK, Target};
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let mut claims = Vec::new();
    let mut commands = Vec::new();
    for t in Target::ALL {
        let (source, _) = t.views();
        claims.push(format!("(current_setting('luminovia.slot_source',true)='{source}' and exists(select from private.{source} a where a.id=c.id and a.lecturer_id=c.lecturer_id))"));
        let sql = t.statement();
        let typed = slot_write::insert_signature(t);
        commands.push(format!("(current_setting('luminovia.slot_source',true)='{source}' and current_query() collate \"C\" in ($slot${sql}$slot$,$slot${typed}$slot$))"));
    }
    let claims = claims.join(" or ");
    let commands = commands.join(" or ");
    let profile = slot_write::profile_signature();
    let busy = slot_write::busy_signature();
    writeln!(
        out,
        r#"create or replace view private.slot_writer_target with(security_barrier=true) as
 select c.lecturer_id from public.job_claims c
 where session_user='{login}'::name and current_user='authenticated'::name
 and auth.uid() is not null and current_setting('request.method',true)='POST'
 and c.id=nullif(current_setting('luminovia.slot_claim',true),'')::uuid
 and c.lecturer_id=nullif(current_setting('luminovia.slot_teacher',true),'')::uuid
 and c.status='confirmed' and ({claims});
create or replace view private.slot_writer_profile with(security_barrier=true) as
 select id from public.profiles where active and id in(select lecturer_id from private.slot_writer_target)
 and current_query() collate "C" in ($lock${LOCK}$lock$,$lock${profile}$lock$) with local check option;
create or replace view private.slot_writer_busy with(security_barrier=true) as
 select starts_at,ends_at from public.lecturer_availability where kind='unavailable'
 and user_id in(select lecturer_id from private.slot_writer_target) and current_query() collate "C" in ($busy${BUSY}$busy$,$busy${busy}$busy$);
revoke all on private.slot_writer_profile,private.slot_writer_busy,private.slot_writer_target from public,anon,authenticated,service_role;
grant select,update(id) on private.slot_writer_profile to authenticated;
grant select on private.slot_writer_busy to authenticated;
select (case when exists(select from pg_trigger t where t.tgrelid='public.assignment_sessions'::regclass
 and t.tgname='assignment_availability_guard' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.check_assignment_availability()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='75344c94b99e3792ce829a0653a47271d5e45f40d6cd5a590f31d832c2911d62'
 and (pg_get_triggerdef(t.oid)='CREATE TRIGGER assignment_availability_guard BEFORE INSERT OR UPDATE OF lecturer_id, starts_at, ends_at, released_at ON public.assignment_sessions FOR EACH ROW EXECUTE FUNCTION private.check_assignment_availability()'
 or obj_description(t.oid,'pg_trigger')='Luminovia Rust session admission v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')))
 then '{login}' else '' end)::regrole;
create or replace trigger assignment_availability_guard before insert or update of lecturer_id,starts_at,ends_at,released_at on public.assignment_sessions
for each row when ((session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0
 and new.claim_id::text=current_setting('luminovia.slot_claim',true) and new.lecturer_id::text=current_setting('luminovia.slot_teacher',true)
 and ({commands})) is not true) execute function private.check_assignment_availability();
select format('comment on trigger assignment_availability_guard on public.assignment_sessions is %L',
 'Luminovia Rust session admission v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex'))
 from pg_trigger t where t.tgrelid='public.assignment_sessions'::regclass and t.tgname='assignment_availability_guard'
\gexec"#
    )
}
