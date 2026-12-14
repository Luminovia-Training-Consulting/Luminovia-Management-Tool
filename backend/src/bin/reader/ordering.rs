//! Build the read model in dependency order before emitting any view DDL.
//! Declarations are static Rust-owned fragments. A dependency can refer to
//! another group even on a fresh installation with no previous reader views.
use super::Projection;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

pub(super) fn name(value: &str) -> io::Result<()> {
    if value.len() > 63
        || !value.starts_with(|c: char| c.is_ascii_lowercase())
        || !value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(io::Error::other(format!(
            "invalid private view name {value}"
        )));
    }
    Ok(())
}

pub(super) fn duplicate(name: &str) -> io::Error {
    io::Error::other(format!("duplicate private view {name}"))
}

pub(super) fn ordered<'a>(groups: &[&'a [Projection]]) -> io::Result<Vec<&'a Projection>> {
    let views: Vec<_> = groups.iter().copied().flatten().collect();
    let mut by_name = BTreeMap::new();
    for (index, view) in views.iter().enumerate() {
        name(view.name)?;
        if by_name.insert(view.name, index).is_some() {
            return Err(duplicate(view.name));
        }
    }
    // Only references to registered private views participate. Table names,
    // helper views provisioned by their own modules and other schemas do not.
    // The dashboard gate is implicit in Projection::emit_rows.
    let gate = *by_name
        .get("dashboard_reader")
        .ok_or_else(|| io::Error::other("missing reader gate"))?;
    let mut waiting = vec![0usize; views.len()];
    let mut consumers = vec![Vec::new(); views.len()];
    let mut ready = BTreeSet::new();
    for (index, view) in views.iter().enumerate() {
        let mut deps = BTreeSet::new();
        if index != gate {
            deps.insert(gate);
        }
        for suffix in view.rows.split("private.").skip(1) {
            let symbol = suffix
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .next()
                .unwrap_or_default();
            if let Some(&producer) = by_name.get(symbol) {
                deps.insert(producer);
            }
        }
        waiting[index] = deps.len();
        if deps.is_empty() {
            ready.insert(index);
        }
        for producer in deps {
            consumers[producer].push(index);
        }
    }
    let mut ordered = Vec::with_capacity(views.len());
    // Stable declaration order among independent readers keeps plans diffable.
    while let Some(index) = ready.pop_first() {
        ordered.push(views[index]);
        for &consumer in &consumers[index] {
            waiting[consumer] -= 1;
            if waiting[consumer] == 0 {
                ready.insert(consumer);
            }
        }
    }
    if ordered.len() != views.len() {
        let pending = views
            .iter()
            .zip(waiting)
            .filter(|(_, count)| *count != 0)
            .map(|(v, _)| v.name)
            .take(8)
            .collect::<Vec<_>>();
        return Err(io::Error::other(format!(
            "cyclic private views: {}",
            pending.join(", ")
        )));
    }
    Ok(ordered)
}
