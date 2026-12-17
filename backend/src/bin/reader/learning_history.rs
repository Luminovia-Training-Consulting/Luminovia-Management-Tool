//! Narrow revision heads for enrolment writes and guarded legacy hooks.
use super::Projection;
use std::io::{self, Write};

#[path = "learning_history/pins.rs"]
mod pins;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("learning_pin_scope", pins::scope()),
    built_view!("learning_pin_versions", pins::versions()),
];

struct Hook {
    event: &'static str,
    name: &'static str,
    routine: &'static str,
    // Exact PostgreSQL 17 pg_get_functiondef fingerprint under pg_catalog.
    definition: &'static str,
    guard: &'static str,
}

const ROW: &str = r#"new.course_run_id::text=current_setting('luminovia.pin_run',true)
 and new.user_id::text=current_setting('luminovia.pin_learner',true)
 and new.status=current_setting('luminovia.pin_status',true) and new.status in ('enrolled','completed')
 and current_setting('request.path',true) in ('/rpc/manage_course_enrolment','/rpc/assign_company_participant_courses',
 '/rpc/enrol_learning_program','/rpc/start_learning_program_course')"#;

const HOOKS: &[Hook] = &[
    Hook {
        event: "BEFORE INSERT OR UPDATE OF status",
        name: "course_enrolment_pin_content_version",
        routine: "pin_course_content_version",
        definition: "e936f3669888b7afc429a80915786890e23670372ecb05459a6e275f7c872797",
        guard: r#"((current_setting('luminovia.pin_operation',true)='insert-v1' and (
 starts_with(current_query(),'with changed as (insert into private.enrol_write_registration(') or
 starts_with(current_query(),'insert into private.participant_assign_enrolments(') or
 starts_with(current_query(),'with changed as (insert into private.path_enrol_courses(')))
 or (current_setting('luminovia.pin_operation',true)='update-v1' and (
 starts_with(current_query(),'update private.enrol_write_registration set status=$1,course_content_version=$2,')
 or starts_with(current_query(),$insert$update private.participant_assign_enrolments set status='enrolled',course_content_version=$2,$insert$))))"#,
    },
    Hook {
        event: "BEFORE INSERT",
        name: "course_enrolment_pin_completion_policy",
        routine: "pin_course_completion_policy",
        definition: "0a127655daeee0e35b0de8c53e805f55824807f98058cd3301532826fdb387cf",
        guard: r#"current_setting('luminovia.pin_operation',true)='insert-v1' and (
 starts_with(current_query(),'with changed as (insert into private.enrol_write_registration(') or
 starts_with(current_query(),'insert into private.participant_assign_enrolments(') or
 starts_with(current_query(),'with changed as (insert into private.path_enrol_courses('))"#,
    },
];

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    HOOKS
        .iter()
        .map(|hook| {
            (
                "public.course_enrolments".to_owned(),
                hook.name.to_owned(),
                hook.routine.to_owned(),
                hook.definition.to_owned(),
            )
        })
        .collect()
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    const PROBE: &str = "luminovia_learning_pin_check";
    const TABLE: &str = "public.course_enrolments";
    for hook in HOOKS {
        let Hook {
            event,
            name,
            routine,
            guard,
            ..
        } = hook;
        let condition = format!(
            "(session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0 and ({ROW}) and ({guard})) is not true"
        );
        let original = &condition;
        let condition = super::writers::activity_guard(original);
        let prior = super::writers::prior_pin_guard(original);
        const PRIOR: &str = "luminovia_learning_pin_prior_check";
        const LEGACY: &str = "luminovia_learning_pin_legacy_check";
        let expected = format!(
            "CREATE TRIGGER {name} {event} ON {TABLE} FOR EACH ROW EXECUTE FUNCTION private.{routine}()"
        );
        let verification = crate::learning_hook::LearningHook {
            table: TABLE,
            name,
            routine,
            definition: hook.definition,
            privileged: true,
            original: &expected,
        }
        .verify(login, [PROBE, LEGACY, PRIOR]);
        writeln!(
            out,
            r#"create trigger {LEGACY} {event} on {TABLE} for each row
when ({original}) execute function private.{routine}();
create trigger {PRIOR} {event} on {TABLE} for each row
when ({prior}) execute function private.{routine}();
create trigger {PROBE} {event} on {TABLE} for each row
when ({condition}) execute function private.{routine}();
{verification};
drop trigger {PRIOR} on {TABLE};
drop trigger {PROBE} on {TABLE};
drop trigger {LEGACY} on {TABLE};
create or replace trigger {name} {event} on {TABLE} for each row
when ({condition}) execute function private.{routine}();
comment on trigger {name} on {TABLE} is 'Luminovia Rust enrolment pins v1';"#
        )?;
    }
    Ok(())
}

#[test]
fn pin_verification_is_bound_to_each_routine_and_its_approved_guards() {
    let mut output = Vec::new();
    install(&mut output, "pin_writer").unwrap();
    let installer = String::from_utf8(output).unwrap();
    for hook in HOOKS {
        let line = installer
            .lines()
            .find(|line| line.contains(hook.definition))
            .unwrap();
        assert!(line.contains(&format!("private.{}()", hook.routine)));
        assert!(line.contains(&format!("CREATE TRIGGER {} {}", hook.name, hook.event)));
        for required in [
            "tgisinternal",
            "tgenabled",
            "prosecdef",
            "proconfig",
            "provolatile",
            "proparallel",
            "proisstrict",
            "proretset",
            "pg_get_triggerdef",
            "pg_get_functiondef",
            "luminovia_learning_pin_legacy_check",
            "luminovia_learning_pin_prior_check",
            "luminovia_learning_pin_check",
        ] {
            assert!(line.contains(required), "{} lacks {required}", hook.name);
        }
        assert!(line.ends_with("THEN 'pin_writer' ELSE '' END) AS regrole);"));
    }
}
