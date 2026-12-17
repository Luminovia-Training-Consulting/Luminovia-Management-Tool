//! Leave immutable rows and permanent-deletion fences untouched.
//! Only a previously checked internal writer statement is eligible. A timed
//! rule expiring between the fact read and the insert is rechecked in PostgreSQL.
use luminovia_backend::invoice_repository::activity_fingerprint;
use luminovia_backend::invoice_repository::business_activity as sql;
use std::io::{self, Write};
const SIGNATURES: &[(&str, &str)] = &[
    (
        "check_claim_capacity()",
        "227a08dca90f6a4b9b246556fb94ed7ab83e94e3bb43adb96399c3daa06a61d5",
    ),
    (
        "active_company_lecturers(uuid)",
        "98aa25a95ca4a261fa18bbfdaf55e0ae7c37388dc7b41ae9283b30a8263a15b8",
    ),
    (
        "apply_role_claim_rate()",
        "2b6dd6eb6c72a27382e73308c4ad6f447cd62ea3873ee3aba39c0ea71930fea2",
    ),
    (
        "calculate_training_components(uuid, jsonb, numeric, numeric, jsonb)",
        "248fcbf652117b937fcb1182ebc1394808e2e87b9773783d89569811f50dbc62",
    ),
    (
        "capture_claim_revenue()",
        "209d5f82706418beb74796170bbb0e7433e9e5385df66211e2b028fc9be754af",
    ),
    (
        "company_lecturer_blocked(uuid, uuid)",
        "4961111e34b0467d3b90f6b6a27ec911018ea18715c34c805c9749089bc30b18",
    ),
    (
        "company_rejected_lecturer(uuid, uuid)",
        "dd46b2e0a0842c95b64884077416ca78ce0415b26ae3c399b720932ec96379a8",
    ),
    (
        "course_json_direct_staffing(uuid, uuid)",
        "efbe2e15df8e0456bd14f0ea3563577de31b8ba7527a3c48ca1a2887e078b0df",
    ),
    (
        "course_lecturer_blocked(uuid, uuid)",
        "3b1f3bfff7af32a95e833724450413b84d09dcc0abaf1a22648881fe122fae45",
    ),
    (
        "enforce_company_rejection_on_claim()",
        "3dcf2591807367aed91fdf74bae9441340e80df7b196f5c7b751ec4c8cbb53b7",
    ),
    (
        "guard_company_lecturer_block_on_claim()",
        "13926c78cb28d7333494bd30af9369d6370d6fdeeac0bbed4783f66fb635f7fd",
    ),
    (
        "guard_training_block_claim()",
        "2baf975fd7c834b66b3dded5f9cb3f66155f362988133d526431589d1a82fb62",
    ),
    (
        "job_lecturer_blocked(uuid, uuid)",
        "9da48b5cff8d052f50a840667a0805b09c1c5359c7d40af7987211ed871f2a15",
    ),
    (
        "job_lecturer_blocked_before_company_audience(uuid, uuid)",
        "1f1e5390aea1b64b49804b56d5c2a9649ffe684e267a0cd5d729b58858b27036",
    ),
    (
        "job_publication_audience_blocks(uuid, uuid)",
        "b88670fde354fb28ba3a7271273d1b12da116467b975d973b6816917c3fd3bfe",
    ),
    (
        "lecturer_actor()",
        "769b701110318e230782bc76c54ecbe27a84d56a765e7f67add962ddcf7d7a6e",
    ),
    (
        "lecturer_job_quote(uuid, uuid)",
        "0c2ec3a223cee24197b7fe4ca651c6befe26190e1db57c0f8de93df30d4938e0",
    ),
    (
        "lecturer_job_quote_before_training_components(uuid, uuid)",
        "4cf1d6907d5b7974045a01e1a82222edef54a5da4416fb58456b373c9420197e",
    ),
    (
        "lecturer_user(uuid)",
        "039509ca44a2bdefc410644708b8d1f9e03318c5a0982e5ec4518a5506048420",
    ),
    (
        "training_block_eligibility(uuid, uuid)",
        "9dbf50f4cd3f652b6db51c0e9f46639af06bc0297bde053d1b1f451daf6ab6a7",
    ),
    (
        "training_block_manager()",
        "18287e6471d1156e18a5aeb3fd0d3d4f2b1edf63f81c8c0ea18c0a185e71d3ce",
    ),
    (
        "training_first_block_in_progress(uuid, uuid, boolean)",
        "c48b66c6e9531093ca323d24e35b5adadc18b4c6036894266f9f6665c1c446d5",
    ),
];

const HOOKS: &[(&str, &str, &str, bool)] = &[
    (
        "claim_capacity_guard",
        "BEFORE INSERT OR UPDATE OF status",
        "check_claim_capacity",
        false,
    ),
    (
        "apply_role_claim_rate",
        "BEFORE INSERT",
        "apply_role_claim_rate",
        true,
    ),
    (
        "capture_claim_revenue",
        "AFTER INSERT",
        "capture_claim_revenue",
        true,
    ),
    (
        "company_rejection_claim_guard",
        "BEFORE INSERT",
        "enforce_company_rejection_on_claim",
        false,
    ),
    (
        "company_lecturer_block_on_claim",
        "BEFORE INSERT OR UPDATE OF job_id, lecturer_id, status",
        "guard_company_lecturer_block_on_claim",
        false,
    ),
    (
        "training_block_claim_guard",
        "BEFORE INSERT OR UPDATE OF status, job_id, lecturer_id",
        "guard_training_block_claim",
        false,
    ),
];

use crate::trigger_verification::{self, Guard, Trigger};

use crate::commands::{path, setting};
use luminovia_backend::invoice_repository::{IntakeWrite, JobCommand, RecordedWrite};
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, QueryBuilder};

fn signed(previous: &str, current: &str) -> Expr {
    crate::trigger_catalogue::signature_hash(Func::cust("pg_catalog.current_query").into()).is_in([
        activity_fingerprint(previous),
        activity_fingerprint(current),
    ])
}
fn command() -> Expr {
    let allocation = setting("luminovia.claim_ledger")
        .eq("rust-v1")
        .and(path().is_in([
            "/rpc/claim_job",
            "/rpc/manual_assign_job",
            "/rpc/manual_assign_job_with_exception",
            "/rpc/confirm_training_block_assignment",
            "/rpc/claim_replacement",
            "/rpc/replace_job_lecturer",
            "/rpc/respond_job_substitution",
        ]))
        .and(signed(
            sql::CREATED_ALLOCATE_CLAIMS,
            JobCommand::Claim.signature(),
        ));
    let plan = path().eq("/rpc/platform_json_plan").and(signed(
        sql::CREATED_PLAN_CAT_CLAIMS,
        RecordedWrite::Claim.signature(),
    ));
    let import = path()
        .is_in([
            "/rpc/import_course_json",
            "/rpc/import_course_json_batch_item",
        ])
        .and(signed(
            sql::CREATED_IMPORT_CLAIMS,
            IntakeWrite::Claim.signature(),
        ));
    let internal = setting("luminovia.claim_ledger")
        .eq("internal")
        .and(Expr::col(("new", "amount")).eq(0))
        .and(Expr::col(("new", "total_amount")).eq(0))
        .and(Expr::col(("new", "currency")).eq("EUR"))
        .and(plan.or(import));
    allocation.or(internal)
}
fn matches(column: &'static str, key: &'static str) -> Expr {
    Expr::col(("new", column)).cast_as("text").eq(setting(key))
}

fn guard(login: &str, financial: bool) -> String {
    let caller = Expr::custom_keyword("SESSION_USER")
        .eq(Expr::val(login).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq(Expr::val("authenticated").cast_as("name")))
        .and(Expr::from(Func::cust("pg_catalog.pg_trigger_depth")).eq(0))
        .and(setting("luminovia.claim_checked").eq("rust-v2"));
    let mut checked = Expr::col(("new", "status"))
        .eq("confirmed")
        .and(matches("job_id", "luminovia.claim_job"))
        .and(matches("lecturer_id", "luminovia.claim_person"))
        .and(matches("idempotency_key", "luminovia.claim_request"));
    // The four admission guards check expiry again at INSERT. The two
    // accounting hooks must never post an already-booked Rust ledger twice.
    if !financial {
        let until = setting("luminovia.claim_until");
        let deadline =
            Expr::from(Func::cust("NULLIF").arg(until.clone()).arg("")).cast_as("timestamptz");
        checked = checked.and(
            until
                .eq("")
                .or(Expr::from(Func::cust("pg_catalog.statement_timestamp")).lt(deadline)),
        );
    }
    // A missing marker (NULL) must also run the installed trigger.
    let approved: Expr = Expr::case(caller, checked.and(command()))
        .finally(false)
        .into();
    let mut predicate = String::new();
    PostgresQueryBuilder.prepare_expr(&approved.is_not(true), &mut predicate);
    predicate
}
pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for &(signature, hash) in SIGNATURES {
        writeln!(
            out,
            "{};",
            trigger_verification::function(login, signature, hash)
        )?;
    }
    let admission = guard(login, false);
    let financial = guard(login, true);
    for &(name, event, func, legacy) in HOOKS {
        let trigger = Trigger {
            table: "public.job_claims",
            name,
            event,
            function: func,
            guard: Guard::Claim { financial: legacy },
        };
        let verify = trigger.verify(login, "");
        let predicate = if legacy { &financial } else { &admission };
        let seal = trigger.comment(login);
        writeln!(
            out,
            r#"{verify};
create or replace trigger {name} {event} on public.job_claims for each row
 when ({predicate})
 EXECUTE FUNCTION private.{func}();
{seal}
 \gexec"#
        )?;
    }
    Ok(())
}

#[test]
fn claim_commands_keep_separate_authorities_and_expiry_checks() {
    for financial in [false, true] {
        let sql = guard("claim_fixture", financial);
        assert_eq!(sql.as_str().contains("luminovia.claim_until"), !financial);
        assert!(sql.as_str().contains("IS NOT TRUE"));
        assert!(sql.as_str().contains("pg_catalog.pg_trigger_depth() = 0"));
        for (old, current) in [
            (sql::CREATED_ALLOCATE_CLAIMS, JobCommand::Claim.signature()),
            (
                sql::CREATED_PLAN_CAT_CLAIMS,
                RecordedWrite::Claim.signature(),
            ),
            (sql::CREATED_IMPORT_CLAIMS, IntakeWrite::Claim.signature()),
        ] {
            for pin in [old, current] {
                assert_eq!(sql.matches(&activity_fingerprint(pin)).count(), 1);
            }
        }
    }
}

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    HOOKS
        .iter()
        .map(|&(name, _, func, _)| {
            let hash = SIGNATURES
                .iter()
                .find(|(signature, _)| signature.strip_suffix("()") == Some(func))
                .map(|&(_, hash)| hash)
                .unwrap_or_default();
            (
                "public.job_claims".into(),
                name.into(),
                func.into(),
                hash.into(),
            )
        })
        .collect()
}
