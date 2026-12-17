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
            privileged: true,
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
