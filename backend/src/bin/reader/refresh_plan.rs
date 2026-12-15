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
    let plan: Vec<Vec<String>> = serde_json::from_slice(&input)?;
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
