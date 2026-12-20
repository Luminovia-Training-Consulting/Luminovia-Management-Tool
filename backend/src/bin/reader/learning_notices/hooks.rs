//! Offline verification of the deployed LMS hooks. A guarded trigger only
//! bypasses its legacy effect for the dedicated writer and matching Rust row.
#[path = "hooks_dao.rs"]
mod dao;
use dao::{HOOKS, Hook, PROBE, write_hook_ddl};
use std::io::{self, Write};

pub(crate) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for hook in HOOKS {
        let Hook {
            table,
            name,
            routine,
            original,
            original_ddl,
            definition,
            guard,
            ..
        } = hook;
        let condition =
            format!("({original}) and (session_user='{login}'::name and ({guard})) is not true");
        let verification = crate::learning_hook::LearningHook {
            table,
            name,
            routine,
            definition,
            // Both grade-release triggers share the pinned SECURITY INVOKER function.
            privileged: *routine != "notify_lms_grade_release",
            original: original_ddl,
        }
        .verify(login, [PROBE]);
        write_hook_ddl(out, hook, &condition, &verification)?;
    }
    Ok(())
}

pub(crate) fn trigger_pins() -> impl Iterator<Item = (String, String, String, String)> {
    HOOKS.iter().map(|h| {
        (
            h.table.to_owned(),
            h.name.to_owned(),
            h.routine.to_owned(),
            h.definition.to_owned(),
        )
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn grade_release_checks_require_invoker_rights() {
        let mut out = Vec::new();
        super::install(&mut out, "luminovia_command").unwrap();
        let sql = String::from_utf8(out).unwrap();
        let checks: Vec<_> = sql
            .lines()
            .filter(|line| line.contains("prosecdef"))
            .collect();
        assert_eq!(checks.len(), super::HOOKS.len());
        for line in checks {
            let expected = if line.contains("notify_lms_grade_release") {
                "FALSE"
            } else {
                "TRUE"
            };
            assert!(line.contains(&format!("\"prosecdef\" = {expected}")));
        }
    }
}
