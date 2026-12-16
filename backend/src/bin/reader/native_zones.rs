//! Keep the original trigger for other clients and mutations. These digests
//! come from the same final activity statements the authenticated writer runs.
use super::business_activity::sql::*;
use sha2::{Digest, Sha256};
use std::io::{self, Write};

const VALIDATOR: &str = "2dbb0a35fc7c2bfd27d048f018090771388d5a4ba720194a82631677d4fb53cf";
const WRITES: &[(&str, &[&str])] = &[
    (
        "profiles",
        &[
            REVIEWED_UPDATED_CATALOGUE_EDIT_PROFILES,
            REVIEWED_UPDATED_PARTICIPANT_PROFILE_WRITE,
            REVIEWED_UPDATED_PROFILES_WRITE_ACCOUNT,
        ],
    ),
    (
        "organisations",
        &[
            CREATED_ACADEMY_CREATE_ORGANISATION,
            CREATED_CATALOGUE_ORG_COMPANY,
            REVIEWED_UPDATED_CATALOGUE_ORG_COMPANY,
            CREATED_CREATE_JOB_COMPANIES,
            CREATED_ORGANISATION_CREATE_ORG,
        ],
    ),
    (
        "jobs",
        &[
            CREATED_ACADEMY_STAFF_POSITION,
            CREATED_CREATE_JOB_JOBS,
            CREATED_LIFECYCLE_NEW_OFFER,
            CREATED_SICK_NEW,
            CREATED_PLAN_CAT_RECORDS,
            CREATED_BLOCK_LOAD_JOBS,
            CREATED_IMPORT_JOBS,
            REVIEWED_UPDATED_LIFECYCLE_OFFER,
        ],
    ),
    (
        "course_runs",
        &[
            REVIEWED_UPDATED_ACADEMY_SCHEDULE_RUN,
            REVIEWED_CREATED_CALENDAR_NEW_RUN,
            REVIEWED_CREATED_CALENDAR_NEW_RUN_2,
            REVIEWED_CREATED_CREATE_JOB_RUNS,
            REVIEWED_CREATED_DUPLICATE_TARGET,
            REVIEWED_UPDATED_LIFECYCLE_RUNS,
            REVIEWED_CREATED_BLOCK_LOAD_RUNS,
            REVIEWED_UPDATED_EDIT_RUN,
            REVIEWED_CREATED_EDIT_RUN,
            REVIEWED_CREATED_IMPORT_RUNS,
        ],
    ),
];

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let company = super::business_activity::statement_for(
        luminovia_backend::invoice_repository::company_create_hooks(),
        "public.organisations",
    )?;
    for &(table, commands) in WRITES {
        let hashes = commands
            .iter()
            .copied()
            .chain((table == "organisations").then_some(company))
            .chain(
                (table == "organisations")
                    .then(|| luminovia_backend::invoice_repository::JobWrite::Company.signature()),
            )
            .map(|sql| format!("'{:x}'", Sha256::digest(sql.as_bytes())))
            .collect::<Vec<_>>()
            .join(",");
        let name = format!("{table}_time_zone");
        let shape = format!(
            "CREATE TRIGGER {name} BEFORE INSERT OR UPDATE OF time_zone ON public.{table} FOR EACH ROW"
        );
        let call = "EXECUTE FUNCTION private.validate_time_zone()";
        let seal = format!(
            "'Luminovia Rust zone {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
        );
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t
 where t.tgrelid='public.{table}'::regclass and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.validate_time_zone()')
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{VALIDATOR}'
 and (pg_get_triggerdef(t.oid)=$expected${shape} {call}$expected$
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} before insert or update of time_zone on public.{table} for each row
 when ((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and current_setting('request.method',true)='POST' and auth.uid() is not null
 and (new.time_zone collate "C"='Europe/Berlin' or new.time_zone collate "C"=current_setting('luminovia.validated_zone',true))
 and encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({hashes})) is not true)
 {call};
select format('comment on trigger {name} on public.{table} is %L',{seal})
 from pg_trigger t where t.tgrelid='public.{table}'::regclass and t.tgname='{name}'
 \gexec"#
        )?;
    }
    Ok(())
}
