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

// Exact-statement guards quote the caller's query, including the view
// being defined. Those names are data, not dependencies. Only skip the
// delimited literal, so a real reference after it still enters the graph.
fn dependencies(sql: &str) -> io::Result<std::borrow::Cow<'_, str>> {
    const GUARD: &str = r#"current_query() collate "C"=$"#;
    let mut rest = sql;
    let mut visible = String::new();
    while let Some((prefix, tail)) = rest.split_once(GUARD) {
        let bad_guard = || io::Error::other("invalid quoted reader statement guard");
        let (tag, body) = tail.split_once('$').ok_or_else(bad_guard)?;
        if !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(bad_guard());
        }
        let (_, after) = body.split_once(&format!("${tag}$")).ok_or_else(bad_guard)?;
        visible.push_str(prefix);
        visible.push(' ');
        rest = after;
    }
    // SeaQuery quotes schema and relation separately. Normalize only for
    // dependency discovery, after removing quoted statement guards.
    const PRIVATE: &str = r#""private".""#;
    if visible.is_empty() && !rest.contains(PRIVATE) {
        return Ok(sql.into());
    }
    visible.push_str(rest);
    if visible.contains(PRIVATE) {
        visible = visible.replace(PRIVATE, "private.");
    }
    Ok(visible.into())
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
        for suffix in dependencies(view.rows())?.split("private.").skip(1) {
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

#[test]
fn quoted_builder_dependencies_precede_their_consumers() {
    static CONSUMER: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        sea_query::Query::select()
            .column("run_id")
            .from(("private", "exam_source"))
            .to_string(sea_query::PostgresQueryBuilder)
    });
    let views = [
        Projection::built("exam_reader", &CONSUMER),
        Projection::new("exam_source", ""),
        Projection::new("dashboard_reader", ""),
    ];
    let order = ordered(&[&views]).unwrap();
    assert_eq!(
        order.iter().map(|view| view.name).collect::<Vec<_>>(),
        ["dashboard_reader", "exam_source", "exam_reader"]
    );
}

#[test]
fn quoted_guard_text_cannot_create_a_false_dependency() {
    let source = r#"current_query() collate "C"=$sql$"private"."not_a_dependency"$sql$ and "private"."exam_source""#;
    let visible = dependencies(source).unwrap();
    assert!(!visible.contains("not_a_dependency"));
    assert!(visible.contains("private.exam_source"));
}
