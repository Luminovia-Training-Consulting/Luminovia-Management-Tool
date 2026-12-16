use std::io::{self, Write};

// The five native command statements already lock the target profile before
// modifying roles. Account replacement closes all active client links; the
// Academy command closes the selected link and removes the client role only
// after the last company assignment. Keep nested, Auth and legacy paths on
// the original lock_compensation_role trigger. The MFA fence is never skipped.
pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    use super::business_activity::sql;
    use luminovia_backend::invoice_repository::activity_fingerprint;
    let [grant, revoke] = luminovia_backend::invoice_repository::academy_assignment_signatures();
    let allowed = [
        ("set_account_roles_checked", sql::REVIEWED_REPLACE_ROLES),
        ("set_account_roles_checked", luminovia_backend::invoice_repository::role_signature()),
        ("academy_set_management", luminovia_backend::invoice_repository::AcademyWrite::Grant.signature()),
        ("academy_set_management", luminovia_backend::invoice_repository::AcademyWrite::Revoke.signature()),
        ("academy_set_management", sql::CREATED_ACADEMY_MANAGE_MANAGEMENT_ROLE),
        ("academy_set_management", sql::DELETED_ACADEMY_MANAGE_MANAGEMENT_ROLE),
        ("academy_set_member_role", sql::CREATED_ACADEMY_ROLE_ASSIGNMENT),
        ("academy_set_member_role", sql::DELETED_ACADEMY_ROLE_ASSIGNMENT),
        ("academy_set_member_role", grant),
        ("academy_set_member_role", revoke),
    ].into_iter().map(|(route, statement)| {
        let digest = activity_fingerprint(statement);
        format!("(current_setting('request.path',true)='/rpc/{route}' and encode(sha256(convert_to(current_query(),'UTF8')),'hex')='{digest}')")
    }).collect::<Vec<_>>().join("\n or ");
    let seal = format!(
        "'Luminovia Rust role locks {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
    );
    let shape = "CREATE TRIGGER lock_compensation_role BEFORE INSERT OR DELETE OR UPDATE ON public.user_roles FOR EACH ROW";
    writeln!(
        out,
        r#"select (case when exists(select from pg_trigger t where t.tgrelid='public.user_roles'::regclass
 and t.tgname='lock_compensation_role' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.lock_compensation_role()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='6038adb212143036fcb61b17186561e122845084928b7c8fe4e9a2d038952e6a'
 and (pg_get_triggerdef(t.oid)='{shape} EXECUTE FUNCTION private.lock_compensation_role()'
 or (starts_with(pg_get_triggerdef(t.oid),'{shape} WHEN ') and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger lock_compensation_role before insert or delete or update on public.user_roles for each row
 when ((session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0
 and current_setting('request.method',true)='POST' and auth.uid() is not null and ({allowed})) is not true)
 execute function private.lock_compensation_role();
select format('comment on trigger lock_compensation_role on public.user_roles is %L',{seal})
 from pg_trigger t where t.tgrelid='public.user_roles'::regclass and t.tgname='lock_compensation_role'
 \gexec"#
    )
}
