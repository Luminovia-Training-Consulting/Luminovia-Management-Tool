//! One position per new order, including copies of historical multi-position
//! orders. Preserve the existing hook for older clients and nested writes.
use super::business_activity::sql;
use luminovia_backend::invoice_repository::CapacityWrite;
use luminovia_backend::invoice_repository::JobRevision;
use luminovia_backend::invoice_repository::activity_fingerprint;
use luminovia_backend::single_capacity_sql as queries;
use std::io::{self, Write};
// Prior installer inputs remain valid during the rolling upgrade.
pub(crate) const ASSIGNMENT: &str =
    "452a94c3aa253f13b85cab0933ae0ca503a33ddd41d918acef385430cccfdec1";
pub(crate) const DEPENDENTS: &str =
    "efc0ed742e3c5d23a0f012d4667173bf044646e8d4ca39618d26c5556a244f4b";

pub(crate) const COMMISSION: &str =
    "b1058b18a562dbbcf0ac395ea682d24639509b3f13a6de3d54f407d23d2fd501";
pub(crate) const PRICE: &str = "a58301fcca3e266eb6d1d1f1cf2222feb58da673e78bbe5e601b6444ede4c8e2";
pub(crate) const DEFAULTS: &str =
    "5b29f6d1563c46316ece81afb98415a26b3a0f3b09b001ff514daf1cc71e8935";

const FUNCTION_SHA: &str = "5c818eb290d784aba1ec3d2891ed7b3ea5e5ed04ad2fef97629e2b5a87200763";

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    vec![(
        "public.jobs".into(),
        "keep_single_lecturer_capacity".into(),
        "keep_single_lecturer_capacity".into(),
        FUNCTION_SHA.into(),
    )]
}

// Recognize only the five exact legacy pins, never arbitrary hex strings.
pub(super) fn capacity_fingerprint(query: &str) -> String {
    match query {
        ASSIGNMENT | DEPENDENTS | COMMISSION | PRICE | DEFAULTS => query.to_owned(),
        _ => activity_fingerprint(query),
    }
}

fn matches(statements: &[&str]) -> String {
    let hashes = statements
        .iter()
        .map(|q| format!("'{}'", capacity_fingerprint(q)))
        .collect::<Vec<_>>()
        .join(",");
    format!("encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({hashes})")
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    // Only expose occupancy for authorized historical multi-position orders.
    for &(source, name) in queries::Source::ALL {
        let lookup = source.lookup();
        let bound =
            luminovia_backend::invoice_repository::builder::statement(&source.retained_query(""))
                .0
                .0;
        writeln!(
            out,
            r#"create or replace view private.retained_{name} with(security_barrier=true) as
 select c.job_id,true as occupied from public.job_claims c join public.jobs j on j.id=c.job_id
 where session_user='{login}'::name and current_user='authenticated'::name and auth.uid() is not null
 and current_query() collate "C" in ('{lookup}', $capacity${bound}$capacity$)
 and j.capacity>1 and c.status='confirmed' and j.id in(select id from private.{name});
revoke all on private.retained_{name} from public,anon,service_role,authenticated;
grant select on private.retained_{name} to authenticated;"#
        )?;
    }

    let one = matches(&[
        luminovia_backend::invoice_repository::AcademyWrite::Position.signature(),
        sql::CREATED_ACADEMY_STAFF_POSITION,
        sql::CREATED_CREATE_JOB_JOBS,
        sql::CREATED_LIFECYCLE_NEW_OFFER,
        sql::CREATED_SICK_NEW,
        luminovia_backend::invoice_repository::JobCommand::Offer.signature(),
        luminovia_backend::invoice_repository::JobCommand::CopyOffer.signature(),
        luminovia_backend::invoice_repository::JobCommand::Sick.signature(),
        sql::CREATED_PLAN_CAT_RECORDS,
        luminovia_backend::invoice_repository::RecordedWrite::Record.signature(),
        sql::CREATED_BLOCK_LOAD_JOBS,
        luminovia_backend::invoice_repository::IntakeWrite::BlockJob.signature(),
        sql::CREATED_IMPORT_JOBS,
        super::business_activity::statement_for(
            luminovia_backend::invoice_repository::import_template_activity_hooks(),
            "public.jobs",
        )?,
        sql::REVIEWED_UPDATED_CREATE_JOB_JOBS,
        JobRevision::Created.signature(),
        sql::REVIEWED_UPDATED_IMPORT_JOBS,
        luminovia_backend::invoice_repository::filled_job_statement(),
        COMMISSION,
        CapacityWrite::Commission.signature(),
        PRICE,
        CapacityWrite::Price.signature(),
        DEFAULTS,
        CapacityWrite::Defaults.signature(),
    ]);
    let legacy = matches(&[
        luminovia_backend::invoice_repository::AcademyWrite::Archive.signature(),
        sql::REVIEWED_UPDATED_ACADEMY_STAFF_POSITION,
        sql::REVIEWED_UPDATED_ALLOCATE_JOBS,
        JobRevision::Allocate.signature(),
        sql::REVIEWED_UPDATED_REPLAN_JOBS,
        JobRevision::Replan.signature(),
        sql::REVIEWED_UPDATED_REPLAN_JOBS_2,
        JobRevision::Details.signature(),
        sql::REVIEWED_UPDATED_REPLAN_JOBS_3,
        JobRevision::Reprice.signature(),
        sql::REVIEWED_UPDATED_CORRECT_JOBS,
        JobRevision::Correct.signature(),
        sql::REVIEWED_UPDATED_CORRECT_JOBS_2,
        JobRevision::Pending.signature(),
        sql::REVIEWED_UPDATED_DISPATCH_WRITE_JOBS,
        JobRevision::Dispatch.signature(),
        sql::REVIEWED_UPDATED_LIFECYCLE_OFFER,
        JobRevision::Edit.signature(),
        sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_2,
        JobRevision::Transition.signature(),
        sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_3,
        JobRevision::Rename.signature(),
        sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_4,
        JobRevision::Status.signature(),
        sql::REVIEWED_UPDATED_MARKET_WRITE_JOBS,
        JobRevision::Matching.signature(),
        sql::REVIEWED_UPDATED_MARKET_WRITE_OFFERS,
        JobRevision::Publication.signature(),
        sql::REVIEWED_UPDATED_MARKET_WRITE_OFFERS_2,
        JobRevision::Publish.signature(),
        sql::REVIEWED_UPDATED_RELEASE_WRITE_JOBS,
        JobRevision::Release.signature(),
        sql::REVIEWED_UPDATED_RELEASE_WRITE_JOBS_2,
        JobRevision::ClearDeadline.signature(),
        sql::REVIEWED_UPDATED_RELEASE_WRITE_JOBS_3,
        JobRevision::Reopen.signature(),
        sql::REVIEWED_UPDATED_SICK_SOURCE,
        JobRevision::Sick.signature(),
        sql::REVIEWED_UPDATED_BLOCK_EDIT_JOBS,
        luminovia_backend::invoice_repository::IntakeWrite::Edit.signature(),
    ]);
    // Only exact removal-view writes qualify. Their respective gates pin
    // the separately provisioned login, operation, target and permit.
    let removal = matches(&[
        ASSIGNMENT,
        DEPENDENTS,
        CapacityWrite::Assignment.signature(),
        CapacityWrite::Dependents.signature(),
    ]);
    writeln!(
        out,
        r#"lock table public.jobs in share row exclusive mode;
select (case when exists(select from pg_trigger t where t.tgrelid='public.jobs'::regclass
 and t.tgname='keep_single_lecturer_capacity' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.keep_single_lecturer_capacity()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{FUNCTION_SHA}'
 and (pg_get_triggerdef(t.oid)='CREATE TRIGGER keep_single_lecturer_capacity BEFORE INSERT OR UPDATE ON public.jobs FOR EACH ROW EXECUTE FUNCTION private.keep_single_lecturer_capacity()'
 or obj_description(t.oid,'pg_trigger')='Luminovia Rust positions {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')))
 then '{login}' else '' end)::regrole;
create or replace trigger keep_single_lecturer_capacity before insert or update on public.jobs for each row
 when ((pg_trigger_depth()=0 and new.capacity>=1 and (
   (session_user='{login}'::name and current_user='authenticated'::name and auth.uid() is not null
     and ((new.capacity=1 and {one}) or {legacy}))
   or (current_user=session_user and current_setting('role')='none'
     and current_setting('request.path',true)='/rpc/deletion_execution'
     and nullif(current_setting('private.deletion_operation',true),'')=current_setting('luminovia.removal_operation',true)
     and nullif(current_setting('private.deletion_permit',true),'') is not null and {removal})
 )) is not true)
 execute function private.keep_single_lecturer_capacity();
select format('comment on trigger keep_single_lecturer_capacity on public.jobs is %L',
 'Luminovia Rust positions {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex'))
 from pg_trigger t where t.tgrelid='public.jobs'::regclass and t.tgname='keep_single_lecturer_capacity'
\gexec"#
    )
}

#[test]
fn import_job_updates_use_the_same_capacity_gate() {
    let mut output = Vec::new();
    install(&mut output, "import_job_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let single_position_gate = output
        .lines()
        .find(|line| line.contains("new.capacity=1 and"))
        .unwrap();
    let old = sql::REVIEWED_UPDATED_IMPORT_JOBS;
    let new = luminovia_backend::invoice_repository::filled_job_statement();
    assert_ne!(old, new);
    for command in [old, new] {
        assert!(single_position_gate.contains(&format!("'{}'", activity_fingerprint(command))));
    }
}
