//! One dependency order for fresh installs and paused-scheduler refreshes.
//! The private job projection is consumed only through narrower views.
use super::provision::{Access, view};
use sea_query::SelectStatement;
use std::io::{self, Write};

mod authority;
mod candidates;
mod evidence;
mod offer;
mod slots;

type Definition = (&'static str, fn() -> SelectStatement, Access);
const VIEWS: &[Definition] = &[
    ("plan", authority::plan, Access::State),
    ("permitted", authority::permitted, Access::Read),
    ("publish", authority::publish, Access::Publish),
    ("receipts", authority::receipts, Access::Receipt),
    ("job", authority::job, Access::Internal),
    ("offer", offer::offer, Access::Read),
    ("slots", slots::slots, Access::Read),
    ("claims", slots::claims, Access::Read),
    ("topics", slots::topics, Access::Read),
    ("candidates", candidates::candidates, Access::Read),
    ("contract_facts", evidence::contract_facts, Access::Read),
    ("credentials", evidence::credentials, Access::Read),
    ("notices", evidence::notices, Access::Insert),
];

pub(super) fn remove(w: &mut impl Write) -> io::Result<()> {
    for (name, _, _) in VIEWS.iter().rev() {
        writeln!(w, "drop view if exists portal_publication.{name} restrict;")?;
    }
    Ok(())
}

pub(super) fn install(w: &mut impl Write) -> io::Result<()> {
    for &(name, build, access) in VIEWS {
        view(w, name, build(), access)?;
    }
    Ok(())
}

#[test]
fn publication_writer_can_only_change_checked_rows() {
    let mut output = Vec::new();
    install(&mut output).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert_eq!(sql.matches(" with local check option;").count(), 4);
    assert!(!sql.contains("grant select on portal_publication.job "));
    for (name, rights) in [
        ("plan", "select,update(state)"),
        ("publish", "select,update(status,lifecycle_version)"),
        ("receipts", "select(payload),insert"),
        ("notices", "insert"),
    ] {
        let (_, definition) = sql
            .split_once(&format!("create view portal_publication.{name} "))
            .unwrap();
        let body = definition.split_once(";\n").unwrap().0;
        assert!(body.ends_with(" with local check option"), "{name}");
        assert!(sql.contains(&format!(
            "grant {rights} on portal_publication.{name} to luminovia_publication;"
        )));
    }
}
