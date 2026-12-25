//! Render automatic refreshes in one sandbox. Each script still runs in
//! its own database session with its original transaction boundaries.
use std::collections::BTreeSet;
use std::io::{self, Read, Write};

const MAX_INPUT: u64 = 4096;
const MAX_OUTPUT: usize = 32 * 1024 * 1024;
const INVENTORY: &str = include_str!("projection-inventory.json");

fn invalid() -> io::Error {
    io::Error::other("invalid automatic projection refresh")
}

fn validate(plan: &[Vec<String>]) -> io::Result<()> {
    let inventory: serde_json::Value = serde_json::from_str(INVENTORY)?;
    let refresh = inventory["refresh"].as_array().ok_or_else(invalid)?;
    let operator = inventory["operatorOnly"].as_array().ok_or_else(invalid)?;
    let (base, steps) = plan.split_first().ok_or_else(invalid)?;
    if !(1..=2).contains(&base.len()) || refresh.len() < 2 {
        return Err(invalid());
    }
    let mut logins = BTreeSet::new();
    let mut reserve = |role: &String| {
        if !super::valid(role) || role.starts_with("pg_") || !logins.insert(role.clone()) {
            return Err(invalid());
        }
        Ok(())
    };
    for role in base {
        reserve(role)?;
    }
    let mut remaining = refresh[2..].iter();
    for step in steps {
        let [selector, login] = step.as_slice() else {
            return Err(invalid());
        };
        // A strict subsequence forbids repeated or out-of-order refreshes.
        if !selector.starts_with("--")
            || operator.iter().any(|name| name == selector)
            || !remaining.any(|name| name == selector)
        {
            return Err(invalid());
        }
        if selector == "--mail-writer" {
            if base.get(1) != Some(login) {
                return Err(invalid());
            }
        } else {
            reserve(login)?;
        }
    }
    Ok(())
}

pub(super) fn run(out: &mut impl Write) -> io::Result<()> {
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut input)?;
    if input.len() as u64 > MAX_INPUT {
        return Err(invalid());
    }
    render(&input, out)
}

fn render(input: &[u8], out: &mut impl Write) -> io::Result<()> {
    let plan: Vec<Vec<String>> = serde_json::from_slice(input)?;
    validate(&plan)?;
    let mut script = Vec::new();
    let mut remaining = MAX_OUTPUT;
    for args in plan {
        script.clear();
        super::emit(args.into_iter(), &mut script)?;
        if script.is_empty() || script.contains(&0) || script.len() >= remaining {
            return Err(invalid());
        }
        remaining -= script.len() + 1;
        out.write_all(&script)?;
        out.write_all(&[0])?;
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_rejects_misordered_workers_before_emitting_the_base() {
        let mut output = Vec::new();
        let invalid = br#"[["portal_reader","portal_command"],["--calendar","feed_login"],["--chat-keys","chat_login"]]"#;
        assert!(render(invalid, &mut output).is_err());
        assert!(output.is_empty());
    }

    #[test]
    fn refresh_installs_directory_and_assignment_views_before_commit() {
        let mut output = Vec::new();
        render(br#"[["portal_reader","portal_command"]]"#, &mut output).unwrap();
        let sql = std::str::from_utf8(output.strip_suffix(&[0]).unwrap()).unwrap();
        assert!(!sql.contains('\0'));
        assert!(sql.starts_with(crate::reader_dao::TX_BEGIN_LOCKED));
        assert!(sql.trim_end().ends_with(crate::reader_dao::TX_COMMIT));
        let position = |name| {
            sql.find(&format!("create or replace view private.{name} "))
                .unwrap_or_else(|| panic!("missing projection {name}"))
        };
        let readiness = position("people_readiness");
        assert!(position("people_staff") < readiness);
        assert!(
            sql[readiness..]
                .split_once(';')
                .unwrap()
                .0
                .contains("confirmed_after_invite")
        );
        assert!(sql.contains("grant select on private.people_readiness to authenticated;"));

        let creator = position("course_room_creator");
        assert!(position("reader_installation") < creator);
        assert!(position("allocation_scope") < creator);
        let insert = position("course_room_insert");
        assert!(creator < insert);
        assert!(sql[creator..insert].contains("as lms_enabled"));
        assert!(
            sql[insert..]
                .split_once(';')
                .unwrap()
                .0
                .contains("c.lms_enabled")
        );
    }
}
